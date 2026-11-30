//! Opt-in LAN transport remote. Socket work stays on one bounded worker;
//! only the workstation control thread invokes registered audio operations.
use serde_json::{Value,json};
use std::{io::{Read,Write},net::{TcpListener,TcpStream,UdpSocket},sync::{Arc,Mutex,mpsc},thread,time::{Duration,Instant}};
const PAGE:&str=include_str!("RemoteControl.html");
const WEB_DAW_ORIGIN:&str="https://mirror.prismals.net";
// Local hosting must not accept public-network peers. This is an application
// boundary, not an OS firewall: native third-party code is not sandboxed by it.
fn local_peer(address:std::net::IpAddr)->bool {
 match address {
  std::net::IpAddr::V4(ip)=>ip.is_loopback()||ip.is_private()||ip.is_link_local(),
  std::net::IpAddr::V6(ip)=>ip.is_loopback()||ip.is_unique_local()||ip.is_unicast_link_local()||ip.to_ipv4_mapped().is_some_and(|ip|local_peer(ip.into())),
 }
}

#[derive(Clone,Copy,Default)]
struct Access<'a> { legacy_plugins:bool, web_daw_host:Option<&'a str> }
enum Operation {
 Transport(String),
 Session { name: &'static str, payload: Value },
}
struct Command {operation:Operation,deadline:Instant,reply:mpsc::SyncSender<Value>}
struct Shared {status:Value,updated:Instant,controller:Value,controller_at:Instant}
impl Shared {fn new(status:Value)->Self{Self{status,updated:Instant::now(),controller:Value::Null,controller_at:Instant::now()}}}
pub(crate) struct Server {commands:mpsc::Receiver<Command>,shared:Arc<Mutex<Shared>>,stop:Arc<std::sync::atomic::AtomicBool>,worker:Option<thread::JoinHandle<()>>,pub pairing_url:String}
impl Server {
 pub fn start()->Result<Self,String>{
  Self::start_on(std::net::Ipv4Addr::UNSPECIFIED,false,false,std::env::var("WORMWOOD_PLUGIN_BRIDGE").as_deref()==Ok("1"),true)
 }
 pub fn start_local(web_daw:bool,legacy_plugins:bool)->Result<Self,String>{
  Self::start_on(std::net::Ipv4Addr::LOCALHOST,true,web_daw,legacy_plugins,true)
 }
 #[cfg(target_os="macos")]
 pub fn start_foreground()->Result<Self,String>{
  Self::start_on(std::net::Ipv4Addr::LOCALHOST,true,true,false,false)
 }
 fn start_on(bind:std::net::Ipv4Addr,session:bool,web_daw:bool,legacy_plugins:bool,print_link:bool)->Result<Self,String>{
  let port=std::env::var("WORMWOOD_REMOTE_PORT").unwrap_or_else(|_|if session {"18749"}else{"18741"}.into()).parse::<u16>().map_err(|_|"invalid remote port")?;
  let listener=TcpListener::bind((bind,port)).map_err(|e|e.to_string())?;
  listener.set_nonblocking(true).map_err(|e|e.to_string())?;
  let mut bytes=[0u8;24];std::fs::File::open("/dev/urandom").and_then(|mut f|f.read_exact(&mut bytes)).map_err(|e|e.to_string())?;
  let token=bytes.iter().map(|b|format!("{b:02x}")).collect::<String>();
  let port=listener.local_addr().map_err(|e|e.to_string())?.port();
  let socket=UdpSocket::bind("0.0.0.0:0").map_err(|e|e.to_string())?;
  let ip=socket.connect("192.0.2.1:80").and_then(|_|socket.local_addr()).map(|a|a.ip().to_string()).unwrap_or_else(|_|"127.0.0.1".into());
  let ip=if bind.is_loopback(){bind.to_string()}else{ip};
  let url=format!("http://{ip}:{port}/#{token}");
  if print_link {eprintln!("Mirror phone remote: {url}");}
  #[cfg(target_os="macos")]
  if !session {unsafe extern "C" {fn ww_remote_pairing_url(url:*const std::ffi::c_char);}let text=std::ffi::CString::new(&*url).unwrap();unsafe{ww_remote_pairing_url(text.as_ptr());}}
  let shared=Arc::new(Mutex::new(Shared::new(json!({"available":false}))));
  let stop=Arc::new(std::sync::atomic::AtomicBool::new(false));let (tx,commands)=mpsc::sync_channel(16);
  let worker_shared=shared.clone();let worker_stop=stop.clone();
  // The opt-in audio bridge needs sub-block service latency. Normal session
  // sync retains its lower-frequency poll; neither path busy-spins.
  let poll=Duration::from_millis(if session&&(web_daw||legacy_plugins){1}else{10});
  let worker=thread::spawn(move||{
   let web_daw_host=(web_daw&&bind.is_loopback()).then(||format!("{bind}:{port}"));
   let access=Access{legacy_plugins,web_daw_host:web_daw_host.as_deref()};
   while !worker_stop.load(std::sync::atomic::Ordering::Relaxed){
    match listener.accept(){Ok((mut stream,peer))=>{if !local_peer(peer.ip()){continue;}if let Err(error)=serve(&mut stream,&token,&tx,&worker_shared,access){eprintln!("Mirror local transport: {error}");}},Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>thread::sleep(poll),Err(_)=>break}
   }
  });
  Ok(Self{commands,shared,stop,worker:Some(worker),pairing_url:url})
 }
 pub fn pump(&mut self,mut invoke:impl FnMut(&str,Value)->Result<Value,String>){
  for _ in 0..16 {let Ok(command)=self.commands.try_recv()else{break};
   if Instant::now()>command.deadline {continue;}
   let result=match command.operation {
    Operation::Session {name,payload}=>invoke(name,payload).unwrap_or_else(|error|json!({"ok":false,"error":error})),
    Operation::Transport(action)=>{
     let action=match action.as_str(){"rewind"=>"stop","stop"=>"pause",s=>s};
     match invoke("EnvironmentAudioSystem.Transport",json!({"action":action})) {
      Ok(value)=>json!({"ok":true,"transport":value}),
      Err(error)=>json!({"ok":false,"error":error}),
     }
    }
   };
   let _=command.reply.try_send(result);
  }
  if self.shared.lock().is_ok_and(|s|s.updated.elapsed()<Duration::from_millis(100)){return;}
  let status=match invoke("EnvironmentAudioSystem.Status",Value::Null){Ok(v)=>json!({"available":v["session_available"]==true||v["transport"].is_object(),"transport":v["transport"],"sync_only":v["session_available"]==true}),Err(e)=>json!({"available":false,"error":e})};
  if let Ok(mut shared)=self.shared.lock(){shared.status=status;shared.updated=Instant::now();}
 }
}
impl Drop for Server {
 fn drop(&mut self){
  self.stop.store(true,std::sync::atomic::Ordering::Relaxed);
  // The control loop is finished. Drop queued reply senders before joining
  // the socket worker so an unacknowledged request can finish immediately.
  let (_,closed)=mpsc::channel();
  drop(std::mem::replace(&mut self.commands,closed));
  if let Some(worker)=self.worker.take(){let _=worker.join();}
 }
}
fn write_response(stream:&mut TcpStream,code:&str,kind:&str,body:&[u8],cors:bool)->std::io::Result<()>{
 let mut headers=format!("HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'\r\n",body.len());
 if cors {headers.push_str(&format!("Access-Control-Allow-Origin: {WEB_DAW_ORIGIN}\r\nVary: Origin\r\n"));}
 headers.push_str("\r\n");
 stream.write_all(headers.as_bytes())?;
 stream.write_all(body)
}
fn web_daw_method(path:&str)->Option<&'static str>{
 match path {
  "/status"|"/session"|"/history"=>Some("GET"),
  "/session-update"|"/plugin-capabilities"|"/plugin-process"=>Some("POST"),
  _=>None,
 }
}
fn web_daw_preflight(stream:&mut TcpStream,method:&str,private_network:bool)->std::io::Result<()>{
 write!(stream,"HTTP/1.1 204 No Content\r\nConnection: close\r\nAccess-Control-Allow-Origin: {WEB_DAW_ORIGIN}\r\nAccess-Control-Allow-Methods: {method}\r\nAccess-Control-Allow-Headers: Authorization, Content-Type\r\nAccess-Control-Max-Age: 300\r\nVary: Origin, Access-Control-Request-Method, Access-Control-Request-Headers, Access-Control-Request-Private-Network\r\n")?;
 if private_network {stream.write_all(b"Access-Control-Allow-Private-Network: true\r\n")?;}
 stream.write_all(b"\r\n")
}
fn serve(stream:&mut TcpStream,token:&str,commands:&mpsc::SyncSender<Command>,shared:&Arc<Mutex<Shared>>,access:Access<'_>)->std::io::Result<()>{
 // Accepted sockets may inherit the nonblocking listener mode on macOS.
 // Read the bounded request with timeouts instead of resetting early arrivals.
 stream.set_nonblocking(false)?;
 stream.set_read_timeout(Some(Duration::from_millis(300)))?;stream.set_write_timeout(Some(Duration::from_millis(300)))?;
 let started=Instant::now();
 let mut data=Vec::new();let mut buf=[0;1024];
 let end=loop{if started.elapsed()>Duration::from_secs(1){return Ok(())}let n=stream.read(&mut buf)?;if n==0{return Ok(())}data.extend_from_slice(&buf[..n]);if data.len()>4096{return write_response(stream,"413 Payload Too Large","text/plain",b"Request too large",false)}if let Some(i)=data.windows(4).position(|w|w==b"\r\n\r\n"){break i+4}};
 let header=String::from_utf8_lossy(&data[..end]);let mut lines=header.lines();let first=lines.next().unwrap_or("");let mut parts=first.split_whitespace();let method=parts.next().unwrap_or("");let path=parts.next().unwrap_or("").to_owned();
 let headers:Vec<_>=lines.filter_map(|l|l.split_once(':')).map(|(k,v)|(k.to_ascii_lowercase(),v.trim().to_owned())).collect();
 let get=|name:&str|headers.iter().find(|(k,_)|k==name).map(|(_,v)|v.as_str());
 let direct=access.web_daw_host.is_some()&&get("origin")==Some(WEB_DAW_ORIGIN);
 if direct {
  // Keep browser CORS separate from the legacy same-origin remote and relay.
  // Only the paired Sleep host accepts this origin, at its loopback address.
  let allowed=web_daw_method(&path);
  let ambiguous=headers.iter().enumerate().any(|(index,(name,_))|
   matches!(name.as_str(),"origin"|"host"|"authorization"|"content-type"|"content-length"|"access-control-request-method"|
    "access-control-request-headers"|"access-control-request-private-network")&&headers[..index].iter().any(|(key,_)|key==name));
  if get("host")!=access.web_daw_host||ambiguous||get("transfer-encoding").is_some()||allowed.is_none(){
   return write_response(stream,"403 Forbidden","application/json",b"{\"error\":\"Web DAW request rejected\"}",false)
  }
  if method=="OPTIONS" {
   let requested=get("access-control-request-headers").unwrap_or("").split(',').map(str::trim);
   let valid_headers=requested.clone().any(|header|header.eq_ignore_ascii_case("authorization"))&&
    requested.clone().all(|header|header.eq_ignore_ascii_case("authorization")||header.eq_ignore_ascii_case("content-type"));
   let private_network=get("access-control-request-private-network");
   if get("access-control-request-method")!=allowed||!valid_headers||!matches!(private_network,None|Some("true")){
    return write_response(stream,"403 Forbidden","application/json",b"{\"error\":\"Web DAW preflight rejected\"}",false)
   }
   return web_daw_preflight(stream,allowed.unwrap(),private_network.is_some())
  }
  if Some(method)!=allowed {
   return write_response(stream,"405 Method Not Allowed","application/json",b"{}",false)
  }
  stream.set_nodelay(true)?;
 }
 let response=|stream:&mut TcpStream,code:&str,kind:&str,body:&str|write_response(stream,code,kind,body.as_bytes(),direct);
 if method=="GET"&&path=="/"{return response(stream,"200 OK","text/html; charset=utf-8",PAGE)}
 if get("authorization")!=Some(format!("Bearer {token}").as_str()){return response(stream,"403 Forbidden","application/json","{\"error\":\"Pairing required\"}")}
 if !direct {if let Some(origin)=get("origin"){if Some(origin.strip_prefix("http://").unwrap_or("!"))!=get("host"){return response(stream,"403 Forbidden","application/json","{\"error\":\"Origin rejected\"}")}}}
 if direct&&method=="POST"&&!get("content-type").is_some_and(|value|value.split(';').next().is_some_and(|value|value.trim().eq_ignore_ascii_case("application/json"))){
  return response(stream,"415 Unsupported Media Type","application/json","{}")
 }
 if method=="GET"&&(path=="/session"||path=="/history"){let session=crate::workstation::host_audio::session(path=="/session");let bytes=serde_json::to_vec(&session).unwrap();return write_response(stream,"200 OK","application/json",&bytes,direct)}
 if method=="GET"&&path=="/audio"{let bytes=crate::workstation::host_audio::drain();write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",bytes.len())?;stream.write_all(&bytes)?;return Ok(())}
 if method=="GET"&&path=="/status"{let shared=shared.lock().unwrap();let value=if shared.updated.elapsed()>Duration::from_secs(2){json!({"available":false,"error":"Desktop workstation is not responding"})}else{shared.status.clone()};return response(stream,"200 OK","application/json",&value.to_string())}
 if method!="POST"||!matches!(path.as_str(),"/command"|"/controller"|"/session-update"|"/plugin-process"|"/plugin-capabilities"){return response(stream,"404 Not Found","application/json","{}")}
 let allow_plugins=direct||access.legacy_plugins;
 if path=="/plugin-process"&&!allow_plugins{return response(stream,"404 Not Found","application/json","{}")};
 let len=get("content-length").and_then(|s|s.parse::<usize>().ok()).unwrap_or(0);if len==0||len>if path=="/session-update"{72*1024*1024}else if path=="/plugin-process"{256*1024}else{1024}{return response(stream,"400 Bad Request","application/json","{}")}
 drop(header);
 while data.len()<end+len{if started.elapsed()>Duration::from_secs(if path=="/session-update"{30}else{1}){return Ok(())}let n=stream.read(&mut buf)?;if n==0{return Ok(())}data.extend_from_slice(&buf[..n]);if data.len()>72*1024*1024+4096{return Ok(())}}
 let session_operation=match path.as_str(){
  "/session-update"=>Some("session-update"),
  "/plugin-process"=>Some("plugin-process"),
  "/plugin-capabilities"=>Some("plugin-capabilities"),
  _=>None,
 };
 if let Some(name)=session_operation {
  let payload:Value=match serde_json::from_slice(&data[end..end+len]){Ok(v)=>v,Err(_)=>return response(stream,"400 Bad Request","application/json","{}")};
  let(tx,rx)=mpsc::sync_channel(1);
  if commands.try_send(Command{operation:Operation::Session{name,payload},deadline:Instant::now()+Duration::from_secs(if path=="/plugin-process"{2}else{60}),reply:tx}).is_err(){return response(stream,"503 Service Unavailable","application/json","{}")}
  let mut value=rx.recv_timeout(Duration::from_secs(if path=="/plugin-process"{2}else{60})).unwrap_or(json!({"ok":false,"error":"No acknowledgement; reconnect before retrying"}));
  if !allow_plugins&&path=="/plugin-capabilities"&&value["ok"]==true{value["enabled"]=json!(false);}
  return response(stream,"200 OK","application/json",&value.to_string());
 }
 if path=="/controller" {
  let value=serde_json::from_slice::<Value>(&data[end..end+len]).ok();
  let Some(value)=value.filter(valid_controller)else{return response(stream,"400 Bad Request","application/json","{\"error\":\"Invalid controller packet\"}")};
  let mut shared=shared.lock().unwrap();shared.controller=value;shared.controller_at=Instant::now();
  return response(stream,"200 OK","application/json","{\"ok\":true}");
 }
 let action=serde_json::from_slice::<Value>(&data[end..end+len]).ok().and_then(|v|v["action"].as_str().map(str::to_owned));
 let Some(action)=action.filter(|s|matches!(s.as_str(),"play"|"stop"|"rewind"|"record"))else{return response(stream,"400 Bad Request","application/json","{\"error\":\"Unknown action\"}")};
 let(tx,rx)=mpsc::sync_channel(1);if commands.try_send(Command{operation:Operation::Transport(action),deadline:Instant::now()+Duration::from_millis(700),reply:tx}).is_err(){return response(stream,"503 Service Unavailable","application/json","{\"error\":\"Desktop busy\"}")}
 // Never retry a command automatically: timeout means its outcome is unknown.
 let value=rx.recv_timeout(Duration::from_millis(750)).unwrap_or_else(|_|json!({"error":"No acknowledgement; check desktop status before trying again"}));
 response(stream,"200 OK","application/json",&value.to_string())
}

fn valid_controller(v:&Value)->bool {
 ["left","right"].iter().all(|k|v[*k].as_array().is_some_and(|a|a.len()==2&&a.iter().all(|n|n.as_f64().is_some_and(|x|x.is_finite()&&x.abs()<=1.))))
 && v["buttons"].as_array().is_some_and(|a|a.len()==16&&a.iter().all(Value::is_boolean))
}
impl Server {
 pub fn controller(&self)->Value {self.shared.lock().ok().filter(|s|s.controller_at.elapsed()<Duration::from_millis(350)).map(|s|s.controller.clone()).unwrap_or(Value::Null)}
}
/// Merge a paired controller into the existing game input envelope. No synthetic OS events.
pub(crate) fn merge_controller(input:&mut Value,packet:&Value,dt:f64,previous:&mut [bool;16]) {
 if !valid_controller(packet){*previous=[false;16];return;}
 let b:[bool;16]=std::array::from_fn(|i|packet["buttons"][i]==true);
 let x=packet["left"][0].as_f64().unwrap();let y=packet["left"][1].as_f64().unwrap();
 let movement=[y< -0.15||b[12],y>0.15||b[13],x< -0.15||b[14],x>0.15||b[15],b[0],b[1]];
 for (i,v) in movement.into_iter().enumerate(){input["move"][i]=json!(input["move"][i]==true||v);}
 for i in 0..2{input["look"][i]=json!(input["look"][i].as_f64().unwrap_or(0.)+packet["right"][i].as_f64().unwrap()*dt.clamp(0.,0.05)*450.);}
 if x.abs()>0.15||y.abs()>0.15 {input["axis"]=json!([x,-y]);}
 input["boost"]=json!(input["boost"]==true||b[10]);
 input["dig"]=json!(input["dig"]==true||b[7]);input["tools"]["work"]=input["dig"].clone();
 input["tools"]["pour"]=json!(input["tools"]["pour"]==true||b[6]);
 input["npc_talk"]=json!(input["npc_talk"]==true||(b[2]&&!previous[2]));
 input["phone"]["interact"]=json!(input["phone"]["interact"]==true||(b[3]&&!previous[3]));
 if b[9]&&!previous[9]{input["pause"]=json!(true);}
 input["remote_controller"]=packet.clone();*previous=b;
}

#[cfg(test)]
mod tests {
 use super::*;
 fn exchange(request:String,consume:bool)->(String,Option<String>){
  exchange_plugins(request,consume,false)
 }
 fn exchange_plugins(request:String,consume:bool,allow_plugins:bool)->(String,Option<String>){
  exchange_admitted(request,consume,Access{legacy_plugins:allow_plugins,web_daw_host:None})
 }
 fn exchange_admitted(request:String,consume:bool,access:Access<'static>)->(String,Option<String>){
  let listener=TcpListener::bind("127.0.0.1:0").unwrap();let address=listener.local_addr().unwrap();
  let shared=Arc::new(Mutex::new(Shared::new(json!({"available":true,"transport":{"playing":true}}))));
  let(tx,rx)=mpsc::sync_channel(16);
  let worker=thread::spawn(move||{let(mut stream,_)=listener.accept().unwrap();serve(&mut stream,"secret",&tx,&shared,access).unwrap();});
  let mut client=TcpStream::connect(address).unwrap();client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();client.write_all(request.as_bytes()).unwrap();
  let action=if consume {let command=rx.recv_timeout(Duration::from_secs(1)).unwrap();let action=match command.operation {Operation::Transport(action)=>action,Operation::Session{name,payload}=>format!("{name}:{payload}")};let body=if action.starts_with("plugin-capabilities:"){json!({"ok":true,"enabled":true,"transport":"local"})}else{json!({"ok":true})};command.reply.send(body).unwrap();Some(action)}else{None};
  let mut response=String::new();client.read_to_string(&mut response).unwrap();worker.join().unwrap();(response,action)
 }
 fn post(auth:&str,origin:&str,action:&str)->String{let body=json!({"action":action}).to_string();format!("POST /command HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {auth}\r\n{origin}Content-Length: {}\r\n\r\n{body}",body.len())}
 const WEB_DAW_ACCESS:Access<'static>=Access{legacy_plugins:false,web_daw_host:Some("127.0.0.1:18749")};
 fn web_request(method:&str,path:&str,origin:&str,host:&str,headers:&str,body:&str)->String{
  format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\n{headers}Content-Length: {}\r\n\r\n{body}",body.len())
 }
 #[test]
 fn paired_web_daw_preflight_is_origin_method_and_path_specific(){
  let host=WEB_DAW_ACCESS.web_daw_host.unwrap();
  let headers="Access-Control-Request-Method: POST\r\nAccess-Control-Request-Headers: authorization, content-type\r\nAccess-Control-Request-Private-Network: true\r\n";
  let request=|path:&str,origin:&str,host:&str,headers:&str|web_request("OPTIONS",path,origin,host,headers,"");
  let allowed=exchange_admitted(request("/plugin-process",WEB_DAW_ORIGIN,host,headers),false,WEB_DAW_ACCESS).0;
  assert!(allowed.starts_with("HTTP/1.1 204"));
  assert!(allowed.contains(&format!("Access-Control-Allow-Origin: {WEB_DAW_ORIGIN}\r\n")));
  assert!(allowed.contains("Access-Control-Allow-Methods: POST\r\n"));
  assert!(allowed.contains("Access-Control-Allow-Private-Network: true\r\n"));
  for invalid in [
   request("/plugin-process","https://mirror.prismals.net.example",host,headers),
   request("/plugin-process",WEB_DAW_ORIGIN,"localhost:18749",headers),
   request("/command",WEB_DAW_ORIGIN,host,headers),
   request("/audio",WEB_DAW_ORIGIN,host,headers),
   request("/controller",WEB_DAW_ORIGIN,host,headers),
   request("/plugin-process",WEB_DAW_ORIGIN,host,&headers.replace("POST","GET")),
   request("/plugin-process",WEB_DAW_ORIGIN,host,&headers.replace("content-type","X-Arbitrary")),
  ]{
   let denied=exchange_admitted(invalid,false,WEB_DAW_ACCESS).0;
   assert!(denied.starts_with("HTTP/1.1 403"),"{denied}");
   assert!(!denied.contains("Access-Control-Allow-Origin"));
  }
  let disabled=exchange_admitted(request("/plugin-process",WEB_DAW_ORIGIN,host,headers),false,Access::default()).0;
  assert!(disabled.starts_with("HTTP/1.1 403"));
 }
 #[test]
 fn paired_web_daw_can_process_with_legacy_relay_disabled(){
  let host=WEB_DAW_ACCESS.web_daw_host.unwrap();
  let authorization="Authorization: Bearer secret\r\nContent-Type: application/json\r\n";
  let request=|path:&str,headers:&str|web_request("POST",path,WEB_DAW_ORIGIN,host,headers,"{}");
  let (reply,hook)=exchange_admitted(request("/plugin-process",authorization),true,WEB_DAW_ACCESS);
  assert!(reply.starts_with("HTTP/1.1 200"));
  assert!(reply.contains(&format!("Access-Control-Allow-Origin: {WEB_DAW_ORIGIN}\r\n")));
  assert_eq!(hook.as_deref(),Some("plugin-process:{}"));
  let (direct,_)=exchange_admitted(request("/plugin-capabilities",authorization),true,WEB_DAW_ACCESS);
  assert!(direct.contains("\"enabled\":true"));
  let (legacy,_)=exchange_admitted(request("/plugin-capabilities",authorization).replace(&format!("Origin: {WEB_DAW_ORIGIN}\r\n"),""),true,WEB_DAW_ACCESS);
  assert!(legacy.contains("\"enabled\":false"));
  for invalid in [
   request("/plugin-process",&authorization.replace("secret","wrong")),
   request("/plugin-process","Content-Type: application/json\r\n"),
   request("/plugin-process",&format!("{authorization}Origin: https://example.com\r\n")),
   request("/session-update",authorization).replace(WEB_DAW_ORIGIN,"https://example.com"),
  ]{
   let denied=exchange_admitted(invalid,false,WEB_DAW_ACCESS).0;
   assert!(denied.starts_with("HTTP/1.1 403"),"{denied}");
  }
  let legacy_request=request("/plugin-process",authorization).replace(&format!("Origin: {WEB_DAW_ORIGIN}\r\n"),"");
  assert!(exchange_admitted(legacy_request,false,WEB_DAW_ACCESS).0.starts_with("HTTP/1.1 404"));
 }
 #[test]fn remote_plugin_endpoint_requires_opt_in_pairing_origin_and_bounded_body(){
  let body=json!({"track":"a","audio":[[0.,0.]]}).to_string();
  let request=|auth:&str,origin:&str,len:usize|format!("POST /plugin-process HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {auth}\r\n{origin}Content-Length: {len}\r\n\r\n{body}");
  assert!(exchange_plugins(request("secret","",body.len()),false,false).0.starts_with("HTTP/1.1 404"));
  assert!(exchange_plugins(request("wrong","",body.len()),false,true).0.starts_with("HTTP/1.1 403"));
  assert!(exchange_plugins(request("secret","Origin: http://evil.example\r\n",body.len()),false,true).0.starts_with("HTTP/1.1 403"));
  assert!(exchange_plugins(request("secret","",256*1024+1),false,true).0.starts_with("HTTP/1.1 400"));
  let (reply,action)=exchange_plugins(request("secret","Origin: http://localhost\r\n",body.len()),true,true);
  assert!(reply.contains("\"ok\":true"));let delivered=action.unwrap();
  let payload:Value=serde_json::from_str(delivered.strip_prefix("plugin-process:").unwrap()).unwrap();
  assert_eq!(payload,json!({"track":"a","audio":[[0.,0.]]}));
 }
 #[test]fn remote_plugin_capability_query_is_authenticated_without_enabling_processing(){
  let request=|auth:&str|format!("POST /plugin-capabilities HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {auth}\r\nContent-Length: 2\r\n\r\n{{}}");
  assert!(exchange(request("wrong"),false).0.starts_with("HTTP/1.1 403"));
  let(reply,action)=exchange(request("secret"),true);assert!(reply.contains("\"ok\":true"));assert!(action.unwrap().starts_with("plugin-capabilities:"));
 }
 #[test]fn remote_rejects_unpaired_and_cross_origin_commands(){
  assert!(exchange(post("wrong","","play"),false).0.starts_with("HTTP/1.1 403"));
  assert!(exchange(post("secret","Origin: http://evil.example\r\n","play"),false).0.starts_with("HTTP/1.1 403"));
 }
 #[test]fn remote_allows_only_explicit_transport_commands(){
  for action in ["play","stop","rewind","record"] {let(response,received)=exchange(post("secret","Origin: http://localhost\r\n",action),true);assert!(response.contains("\"ok\":true"));assert_eq!(received.as_deref(),Some(action));}
  assert!(exchange(post("secret","","delete"),false).0.starts_with("HTTP/1.1 400"));
 }
 #[test]fn remote_status_requires_pairing(){
  assert!(exchange("GET /status HTTP/1.1\r\n\r\n".into(),false).0.starts_with("HTTP/1.1 403"));
  assert!(exchange("GET /status HTTP/1.1\r\nAuthorization: Bearer secret\r\n\r\n".into(),false).0.contains("\"playing\":true"));
 }
 #[test]fn remote_expired_command_never_invokes_transport(){
  let(tx,commands)=mpsc::sync_channel(16);let(reply,rx)=mpsc::sync_channel(1);
  tx.send(Command{operation:Operation::Transport("record".into()),deadline:Instant::now()-Duration::from_secs(1),reply}).unwrap();
  let mut server=Server{commands,shared:Arc::new(Mutex::new(Shared::new(Value::Null))),stop:Arc::new(std::sync::atomic::AtomicBool::new(false)),worker:None,pairing_url:String::new()};
  server.pump(|_,_|panic!("expired command executed"));assert!(rx.try_recv().is_err());
 }
 #[test]fn remote_drop_disconnects_pending_reply_before_joining_worker(){
  let (tx,commands)=mpsc::sync_channel(1);
  let (reply,receiving)=mpsc::sync_channel(1);
  tx.send(Command{operation:Operation::Session{name:"session-update",payload:Value::Null},deadline:Instant::now()+Duration::from_secs(1),reply}).unwrap();
  let (outcome,result)=mpsc::channel();
  let worker=thread::spawn(move||outcome.send(receiving.recv_timeout(Duration::from_secs(1))).unwrap());
  let server=Server{commands,shared:Arc::new(Mutex::new(Shared::new(Value::Null))),stop:Arc::new(std::sync::atomic::AtomicBool::new(false)),worker:Some(worker),pairing_url:String::new()};
  drop(server);
  assert_eq!(result.try_recv().unwrap(),Err(mpsc::RecvTimeoutError::Disconnected));
 }
 #[test]fn remote_stop_and_return_follow_desktop_semantics(){
  for (action,expected) in [("stop","pause"),("rewind","stop"),("record","record"),("play","play")] {
   let(tx,commands)=mpsc::sync_channel(16);let(reply,rx)=mpsc::sync_channel(1);tx.send(Command{operation:Operation::Transport(action.into()),deadline:Instant::now()+Duration::from_secs(1),reply}).unwrap();
   let mut server=Server{commands,shared:Arc::new(Mutex::new(Shared::new(Value::Null))),stop:Arc::new(std::sync::atomic::AtomicBool::new(false)),worker:None,pairing_url:String::new()};
   server.pump(|hook,input|{assert_eq!(hook,"EnvironmentAudioSystem.Transport");assert_eq!(input["action"],expected);Ok(json!({"playing":false}))});assert_eq!(rx.recv().unwrap()["ok"],true);
  }
 }
}

#[cfg(test)]mod controller_tests{
 use super::*;
 fn packet()->Value{json!({"left":[0.,0.],"right":[0.,0.],"buttons":vec![false;16]})}
 #[test]fn controller_axes_buttons_and_expiry(){
  let mut p=packet();p["left"]=json!([1.,-1.]);p["right"]=json!([0.5,-0.5]);p["buttons"][0]=json!(true);p["buttons"][9]=json!(true);
  let mut input=json!({"move":vec![false;6],"look":[0.,0.],"tools":{},"phone":{}});let mut previous=[false;16];
  merge_controller(&mut input,&p,1./60.,&mut previous);assert_eq!(input["move"],json!([true,false,false,true,true,false]));assert_eq!(input["look"],json!([3.75,-3.75]));assert_eq!(input["pause"],true);
  let mut next=json!({"move":vec![false;6],"look":[0.,0.],"tools":{},"phone":{}});merge_controller(&mut next,&p,1./60.,&mut previous);assert_ne!(next["pause"],true);
  merge_controller(&mut next,&Value::Null,0.,&mut previous);assert_eq!(previous,[false;16]);
  let (tx,commands)=mpsc::sync_channel(1);drop(tx);let mut shared=Shared::new(Value::Null);shared.controller=p;shared.controller_at=Instant::now()-Duration::from_secs(1);
  let server=Server{commands,shared:Arc::new(Mutex::new(shared)),stop:Arc::new(std::sync::atomic::AtomicBool::new(false)),worker:None,pairing_url:String::new()};assert!(server.controller().is_null());
 }
 #[test]fn controller_rejects_bad_shapes_and_nonfinite_range(){let mut p=packet();assert!(valid_controller(&p));p["left"][0]=json!(1.1);assert!(!valid_controller(&p));p=packet();p["buttons"]=json!([false]);assert!(!valid_controller(&p));}
}

#[cfg(test)]
mod local_network_policy_tests {
 use super::local_peer;
 #[test]fn local_host_accepts_only_local_address_scopes(){
  for address in ["127.0.0.1","10.3.4.5","172.16.0.1","172.31.255.254","192.168.1.2","169.254.1.2","::1","fd12::1","fe80::1","::ffff:192.168.1.2"] {
   assert!(local_peer(address.parse().unwrap()),"{address}");
  }
  for address in ["8.8.8.8","172.15.0.1","172.32.0.1","192.0.2.1","0.0.0.0","224.0.0.1","::","2001:4860:4860::8888","::ffff:8.8.8.8"] {
   assert!(!local_peer(address.parse().unwrap()),"{address}");
  }
 }
}
