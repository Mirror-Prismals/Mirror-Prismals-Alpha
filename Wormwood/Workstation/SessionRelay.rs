//! Optional encrypted relay child; all network work stays outside the host loop.
use std::{io::{BufRead,BufReader,Read,Write},path::PathBuf,process::{Child,Command,Stdio},sync::mpsc,thread};
const PRODUCTION_ORIGIN:&str="https://api.prismals.net";
const PAIRING_PREFIX:&str="https://mirror.prismals.net/?sync-preview=1#host=";
pub(crate) struct Relay {child:Child,link:mpsc::Receiver<String>,reported_exit:bool}
impl Relay {
 /// Normal startup is local-only. Environment variables must never silently
 /// connect a player's session to the Internet. Automated relay fixtures may
 /// opt into the explicit loopback development service; production relay is
 /// started only by the user's separate Enable Internet Sync action.
 pub fn start(local:&str)->Result<Option<Self>,String>{
  let configured=std::env::var("MIRROR_SYNC_RELAY").ok();
  let development=std::env::var("MIRROR_RELAY_DEVELOPMENT").as_deref()==Ok("1");
  let Some(origin)=automatic_origin(configured.as_deref(),development)else{return Ok(None)};
  Self::start_with_origin(local,origin).map(Some)
 }
 /// Only called after an explicit action on the Sleep (Host) screen. No setting
 /// or secret is persisted; returning from the screen drops the child process.
 pub fn enable(local:&str)->Result<Self,String>{
  let origin=std::env::var_os("MIRROR_SYNC_RELAY").unwrap_or_else(||PRODUCTION_ORIGIN.into());
  Self::start_with_origin(local,&origin.to_string_lossy())
 }
 fn start_with_origin(local:&str,origin:&str)->Result<Self,String>{
  if origin!=PRODUCTION_ORIGIN && !(std::env::var("MIRROR_RELAY_DEVELOPMENT").as_deref()==Ok("1")&&origin=="http://127.0.0.1:8791"){return Err("Invalid session relay origin".into());}
  let executable=if let Some(path)=std::env::var_os("MIRROR_SYNC_HELPER"){PathBuf::from(path)}else{
   std::env::current_exe().map_err(|e|e.to_string())?.parent().ok_or("Missing executable folder")?.join("mirror-sync-host")
  };
  Self::spawn(local,origin,executable)
 }
 fn spawn(local:&str,origin:&str,executable:PathBuf)->Result<Self,String>{
  let (address,token)=local.split_once('#').ok_or("Invalid local pairing link")?;
  if !address.starts_with("http://127.0.0.1:")||token.len()!=48||!token.bytes().all(|b|b.is_ascii_hexdigit()) {return Err("Invalid local pairing link".into());}
  let mut child=Command::new(executable).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e|format!("Could not start encrypted session relay: {e}"))?;
  let mut input=child.stdin.take().ok_or("Relay input missing")?;
  let config=serde_json::json!({"relay":origin,"local":address.trim_end_matches('/'),"token":token});
  if writeln!(input,"{config}").is_err(){let _=child.kill();let _=child.wait();return Err("Could not configure session relay".into());}
  drop(input);
  let output=child.stdout.take().ok_or("Relay output missing")?;
  let (tx,link)=mpsc::sync_channel(1);
  thread::spawn(move||{let mut line=String::new();if BufReader::new(output).take(401).read_line(&mut line).is_ok(){let line=line.trim_end_matches(['\r','\n']);if valid_pairing_link(line){let _=tx.send(line.to_owned());}}});
  Ok(Self{child,link,reported_exit:false})
 }
 pub fn link(&self)->Option<String>{self.link.try_recv().ok()}
 pub fn failed(&mut self)->bool{if self.reported_exit{return false;}if self.child.try_wait().ok().flatten().is_some(){self.reported_exit=true;return true;}false}
}
impl Drop for Relay {fn drop(&mut self){let _=self.child.kill();let _=self.child.wait();}}

fn automatic_origin(configured:Option<&str>,development:bool)->Option<&str> {
 if development && configured==Some("http://127.0.0.1:8791") {configured} else {None}
}

fn valid_pairing_link(line:&str)->bool {
 let Some(parameters)=line.strip_prefix(PAIRING_PREFIX)else{return false};
 let Some((host,rest))=parameters.split_once("&claim=")else{return false};
 let Some((claim,key))=rest.split_once("&key=")else{return false};
 [(host,32),(claim,64),(key,64)].into_iter().all(|(value,size)|value.len()==size&&value.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)))
}

#[cfg(test)]
mod tests {
 use super::*;
 #[test]fn environment_cannot_enable_unattended_internet(){
  assert_eq!(automatic_origin(None,false),None);
  assert_eq!(automatic_origin(Some(PRODUCTION_ORIGIN),false),None);
  assert_eq!(automatic_origin(Some(PRODUCTION_ORIGIN),true),None);
  assert_eq!(automatic_origin(Some("http://127.0.0.1:8791"),false),None);
  assert_eq!(automatic_origin(Some("http://127.0.0.1:8791"),true),Some("http://127.0.0.1:8791"));
 }
 #[test]fn pairing_link_is_exact_and_bounded(){
  let valid=format!("{PAIRING_PREFIX}{}&claim={}&key={}","a".repeat(32),"b".repeat(64),"c".repeat(64));
  assert!(valid_pairing_link(&valid));
  assert!(!valid_pairing_link(&(valid.clone()+"&extra=secret")));
  assert!(!valid_pairing_link(&valid.replace("&key=","&key=z")));
  assert!(!valid_pairing_link(&valid.replace("https://mirror.prismals.net","https://example.com")));
 }
 #[cfg(unix)]
 #[test]fn dropping_relay_reaps_its_helper(){
  use std::os::unix::fs::PermissionsExt;
  let directory=std::env::temp_dir().join(format!("mirror-relay-lifecycle-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
  std::fs::create_dir(&directory).unwrap();std::fs::set_permissions(&directory,std::fs::Permissions::from_mode(0o700)).unwrap();
  let script=directory.join("helper");std::fs::write(&script,"#!/bin/sh\nread config\nexec /bin/sleep 60\n").unwrap();std::fs::set_permissions(&script,std::fs::Permissions::from_mode(0o700)).unwrap();
  let local=format!("http://127.0.0.1:18749/#{}","a".repeat(48));
  let relay=Relay::spawn(&local,PRODUCTION_ORIGIN,script).unwrap();let pid=relay.child.id();let started=std::time::Instant::now();drop(relay);
  assert!(started.elapsed()<std::time::Duration::from_secs(2),"leaving hosting must terminate the helper promptly");
  unsafe extern "C" {fn waitpid(pid:i32,status:*mut i32,options:i32)->i32;}
  let mut status=0;assert_eq!(unsafe{waitpid(pid as i32,&mut status,1)},-1,"helper must already have been reaped when leaving hosting");
  std::fs::remove_dir_all(directory).unwrap();
 }
}
