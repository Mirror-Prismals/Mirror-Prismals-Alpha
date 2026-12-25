//! Native package discovery and lifecycle. No discovery or calls run on audio callbacks.
use crate::platform_runtime::CanonicalPath;
use std::{collections::{BTreeMap,BTreeSet},ffi::c_void,path::{Path,PathBuf}};
use serde_json::{json,Value};
use mirror_mod_api::{Api,Buffer,Entry,HostApi,Slice,ABI_VERSION,ENTRY_SYMBOL};
const MAX_MANIFEST:usize=256*1024;
fn read_metadata(path:&Path)->Result<Value,String>{
 use std::io::Read;
 let meta=std::fs::symlink_metadata(path).map_err(|e|e.to_string())?;
 if !meta.is_file() || meta.len()>MAX_MANIFEST as u64 {
  return Err("Mod metadata must be a regular file up to 256 KiB".into());
 }
 let mut bytes=Vec::new();
 std::fs::File::open(path).map_err(|e|e.to_string())?.take(MAX_MANIFEST as u64+1)
  .read_to_end(&mut bytes).map_err(|e|e.to_string())?;
 if bytes.len()>MAX_MANIFEST{return Err("Mod metadata exceeds 256 KiB".into());}
 serde_json::from_slice(&bytes).map_err(|e|e.to_string())
}
const MAX_REPLY:usize=128*1024*1024;
#[derive(Clone,Debug,PartialEq)]
pub(crate) struct Package {pub id:String,pub name:String,pub version:String,pub root:PathBuf,library:PathBuf,stock:bool,dependencies:Vec<String>,exports:BTreeSet<String>,capabilities:BTreeSet<String>,document_hooks:BTreeMap<String,String>,systems:Vec<Value>,workstation_plugins:Vec<Value>}
fn id(value:&str)->bool{!value.is_empty()&&value.len()<=64&&value.bytes().all(|c|c.is_ascii_lowercase()||c.is_ascii_digit()||c==b'-'||c==b'_')}
fn names(v:&Value,field:&str)->Result<Vec<String>,String>{v[field].as_array().filter(|a|a.len()<=256).ok_or_else(||format!("mod {field} must be a bounded array"))?.iter().map(|v|v.as_str().filter(|s|!s.is_empty()&&s.len()<=128).map(str::to_owned).ok_or_else(||format!("invalid mod {field}"))).collect()}
impl Package {
 pub(crate) fn read(root:&Path)->Result<Self,String>{
  if !std::fs::symlink_metadata(root).map_err(|e|e.to_string())?.is_dir(){
   return Err("Select a mod package directory, not a link".into());
  }
  let root=root.mirror_canonicalize().map_err(|e|format!("mod package {}: {e}",root.display()))?;
  let v=read_metadata(&root.join("mod.json"))?;
  if v["schema_version"]!=1||v["api_version"]!=ABI_VERSION{return Err("unsupported mod manifest/API version".into());}
  let identifier=v["id"].as_str().filter(|s|id(s)).ok_or("invalid mod id")?.to_owned();
  let name=v["name"].as_str().filter(|s|!s.is_empty()&&s.len()<=128).ok_or("invalid mod name")?.to_owned();
  let version=v["version"].as_str().filter(|s|!s.is_empty()&&s.len()<=64).ok_or("invalid mod version")?.to_owned();
  let key=crate::platform_runtime::library_target();
  let stock = v["kind"] == "mirror-stock";
  let library = if stock { PathBuf::new() } else {
  let relative=Path::new(v["libraries"][&key].as_str().ok_or_else(||format!("mod {identifier} has no library for {key}"))?);
  if relative.as_os_str().is_empty()||relative.is_absolute()||relative.components().any(|c|!matches!(c,std::path::Component::Normal(_))){return Err("mod library must be a relative package path".into());}
  root.join(relative) };
  let dependencies=names(&v,"dependencies")?;
  if dependencies.iter().any(|s|!id(s)){return Err("invalid dependency id".into());}
  let exports=names(&v,"exports")?.into_iter().collect();
  let capabilities=names(&v,"capabilities")?.into_iter().collect();
  let document_hooks=serde_json::from_value(v.get("document_hooks").cloned().unwrap_or(json!({}))).map_err(|e|e.to_string())?;
  let systems=serde_json::from_value(v.get("systems").cloned().unwrap_or(json!([]))).map_err(|e|e.to_string())?;
  let workstation_plugins:Vec<Value>=serde_json::from_value(v.get("workstation_plugins").cloned().unwrap_or(json!([]))).map_err(|e|e.to_string())?;
  if workstation_plugins.len()>16{return Err("too many workstation plugin groups".into());}
  Ok(Self{id:identifier,name,version,root,library,stock,dependencies,exports,capabilities,document_hooks,systems,workstation_plugins})
 }
 pub fn asset(&self,relative:&Path)->Result<PathBuf,String>{
  if relative.is_absolute()||relative.components().any(|c|!matches!(c,std::path::Component::Normal(_))){return Err("mod asset must be package-relative".into());}
  let path=self.root.join("Assets").join(relative).mirror_canonicalize().map_err(|e|e.to_string())?;
  let assets=self.root.join("Assets").mirror_canonicalize().map_err(|e|e.to_string())?;
  if !assets.starts_with(&self.root)||!path.starts_with(assets){return Err("mod asset escapes its package".into());}Ok(path)
 }
}
fn order(packages:&BTreeMap<String,Package>,selected:&[String])->Result<Vec<String>,String>{
 fn visit(id:&str,packages:&BTreeMap<String,Package>,active:&mut BTreeSet<String>,done:&mut BTreeSet<String>,out:&mut Vec<String>)->Result<(),String>{
  if done.contains(id){return Ok(());}
  if active.len()>=64||active.len()+done.len()>=256{return Err("Mod dependency limits exceeded".into());}
  if !active.insert(id.into()){return Err(format!("mod dependency cycle at {id}"));}
  let p=packages.get(id).ok_or_else(||format!("selected/required mod {id} is not installed"))?;
  for dependency in &p.dependencies{visit(dependency,packages,active,done,out)?;}
  active.remove(id);done.insert(id.into());out.push(id.into());Ok(())
 }
 let(mut active,mut done,mut out)=(BTreeSet::new(),BTreeSet::new(),Vec::new());
 for id in selected{visit(id,packages,&mut active,&mut done,&mut out)?;}Ok(out)
}
/// Authorize the complete dependency closure before opening the first library.
/// Metadata consumers use the same policy as activation and launcher preflight.
pub(crate) fn trusted_order(packages:&BTreeMap<String,Package>,selected:&[String])->Result<Vec<String>,String>{
 let ordered=order(packages,selected)?;
 for id in &ordered {
  let package=&packages[id];
  crate::native_services::verify_mod_package(id, &package.root)?;
  if &Package::read(&package.root)? != package {return Err(format!("Mod {id} changed during verification"));}
 }
 Ok(ordered)
}
// Browser builds cannot load native shared libraries. Keep manifest/dependency
// validation shared, but reject activation until a WebAssembly mod host exists.
#[cfg(not(any(target_arch="wasm32",target_os="ios")))]
type LibraryLifetime = libloading::Library;
#[cfg(any(target_arch="wasm32",target_os="ios"))]
struct LibraryLifetime;
struct Native {api:*const Api,state:*mut c_void,library:std::sync::Arc<LibraryLifetime>}
// All mutable native calls are serialized by the instance mutex. Pure query
// functions do not access instance state and are the worker-safe fast path.
unsafe impl Send for Native {}
thread_local!{static CALL_STACK:std::cell::RefCell<BTreeSet<usize>>=const{std::cell::RefCell::new(BTreeSet::new())};}
struct CallGuard(usize);
impl CallGuard {
 fn enter(key:usize)->Result<Self,String>{CALL_STACK.with(|stack|if stack.borrow_mut().insert(key){Ok(Self(key))}else{Err("recursive calls into the same native mod are not supported".into())})}
}
impl Drop for CallGuard{fn drop(&mut self){CALL_STACK.with(|stack|{stack.borrow_mut().remove(&self.0);});}}
#[derive(Clone)]struct Loaded {package:Package,native:std::sync::Arc<std::sync::Mutex<Native>>}
impl Loaded {
 #[cfg(target_arch="wasm32")]
 fn open(package:Package)->Result<Self,String>{
  Err(format!("mod {} requires a browser WebAssembly module; native shared libraries cannot run in the browser",package.id))
 }
 #[cfg(not(target_arch="wasm32"))]
 fn open(package:Package)->Result<Self,String>{unsafe{
  #[cfg(not(target_os="ios"))]
  let (api,library) = {
  let path=package.library.mirror_canonicalize().map_err(|e|format!("mod {} library: {e}",package.id))?;
  if !path.starts_with(&package.root){return Err("mod library escapes package".into());}
  crate::native_services::verify_mod_package(&package.id,&package.root)?;
  let library=libloading::Library::new(path).map_err(|e|format!("load mod {}: {e}",package.id))?;
  let entry=library.get::<Entry>(ENTRY_SYMBOL).map_err(|e|e.to_string())?;(entry(), library) };
  #[cfg(target_os="ios")]
  let (api,library):(*const Api,LibraryLifetime) = {
  #[cfg(feature="bundled-prismals")]
  {if package.id=="prismals" && package.library.ends_with("builtin/prismals"){
      (prismals::mirror_mod_v1(),LibraryLifetime)
  } else {return Err(format!("No bundled iOS implementation of {}",package.id));}}
  #[cfg(not(feature="bundled-prismals"))]
  {return Err(format!("This base-only build does not bundle iOS mod {}",package.id));}
  };
  if api.is_null()||(*api).abi!=ABI_VERSION{return Err("native mod API mismatch".into());}
  let mut error=Buffer::empty();let root=package.root.to_str().ok_or("mod root must be UTF-8")?;
  let state=((*api).create)(Slice::new(root.as_bytes()),&mut error);
  let message=read_buffer(error,(*api).free_buffer)?;
  if state.is_null(){return Err(format!("mod {}: {}",package.id,String::from_utf8_lossy(&message)));}
  Ok(Self{package,native:std::sync::Arc::new(std::sync::Mutex::new(Native{api,state,library:std::sync::Arc::new(library)}))})
 }}
 fn call(&mut self,host:&HostApi,context:*mut c_void,hook:&str,input:&Value)->Result<Value,String>{unsafe{
  if !self.package.exports.contains(hook){return Err(format!("mod {} does not export {hook}",self.package.id));}
  let _guard=CallGuard::enter(std::sync::Arc::as_ptr(&self.native) as usize)?;
  let native=self.native.lock().map_err(|_|"native mod mutex poisoned")?;let api=native.api;
  let request=serde_json::to_vec(input).map_err(|e|e.to_string())?;let mut output=Buffer::empty();
  let status=((*api).call)(native.state,host,context,Slice::new(hook.as_bytes()),Slice::new(&request),&mut output);
  let bytes=read_buffer(output,(*api).free_buffer)?;
  if status!=0{return Err(format!("mod {}: {}",self.package.id,String::from_utf8_lossy(&bytes)));}
  serde_json::from_slice(&bytes).map_err(|e|format!("mod {} reply: {e}",self.package.id))
 }}
}
impl Drop for Native{fn drop(&mut self){unsafe{((*self.api).destroy)(self.state);}}}
unsafe fn read_buffer(buffer:Buffer,free:unsafe extern "C" fn(Buffer))->Result<Vec<u8>,String>{
 let valid=buffer.len<=buffer.capacity&&buffer.len<=MAX_REPLY&&(buffer.len==0||!buffer.data.is_null());
 if !valid{return Err("invalid/oversized native mod reply".into());}
 let bytes=if buffer.len==0{Vec::new()}else{unsafe{std::slice::from_raw_parts(buffer.data,buffer.len)}.to_vec()};unsafe{free(buffer)};Ok(bytes)
}
unsafe extern "C" fn unavailable(_context:*mut c_void,_hook:Slice,_input:Slice,out:*mut Buffer)->i32{if !out.is_null(){unsafe{*out=Buffer::new(b"Host calls are unavailable during package inspection".to_vec());}}1}
static INSPECTION_API:HostApi=HostApi{abi:ABI_VERSION,invoke:unavailable,free_buffer:mirror_mod_api::free_buffer};
#[derive(Default)]
pub(crate) struct Manager {available:BTreeMap<String,Package>,selected:Vec<String>,loaded:Vec<Loaded>}
impl Manager {
 pub fn discover(roots:&[PathBuf],selected:&[String])->Result<Self,String>{
  let available=inventory(roots)?;
  let ordered=trusted_order(&available,selected)?;
  let mut loaded=Vec::new();for id in &ordered {
   let package=&available[id];
   if matches!(id.as_str(),"real-summer"|"in-the-box"|"real-tape"|"starried"|"hyacinth"|"color-distortion"|"vinyl-sim") && !package.stock {
    return Err(format!("Install the Mirror stock edition of {} to use it in this instance",package.name));
   }
   if !package.stock {loaded.push(Loaded::open(package.clone())?);}
  }
  Ok(Self{available,selected:ordered,loaded})
 }
 pub fn from_root(root:&Path)->Result<Self,String>{
  let (roots,selected)=selection(root)?;Self::discover(&roots,&selected)
 }
 pub fn enabled(&self,id:&str)->bool{self.selected.iter().any(|selected|selected==id)}
 pub fn provides(&self,capability:&str)->bool{self.selected.iter().any(|id|self.available[id].capabilities.contains(capability))}
 pub fn package_root(&self,id:&str)->Option<&Path>{self.enabled(id).then(||self.available[id].root.as_path())}
 pub fn inspect(&mut self)->Result<Value,String>{
  let mut descriptions=Vec::new();for p in &mut self.loaded{let hook=format!("{}.Describe",p.package.name);if p.package.exports.contains(&hook){descriptions.push(p.call(&INSPECTION_API,std::ptr::null_mut(),&hook,&Value::Null)?);}}
  Ok(json!({"api_version":ABI_VERSION,"available":self.available.values().map(|p|json!({"id":p.id,"name":p.name,"version":p.version,"root":p.root})).collect::<Vec<_>>(),"enabled":self.selected,"descriptions":descriptions}))
 }
}
#[cfg(test)]mod tests{
 use super::*;
 fn package(id:&str,deps:&[&str])->Package{Package{id:id.into(),name:id.into(),version:"1".into(),root:PathBuf::new(),library:PathBuf::new(),stock:false,dependencies:deps.iter().map(|s|s.to_string()).collect(),exports:Default::default(),capabilities:Default::default(),document_hooks:Default::default(),systems:vec![],workstation_plugins:vec![]}}
 #[test]fn dependency_order_is_deterministic_and_disabled_packages_stay_unloaded(){let p=BTreeMap::from([("a".into(),package("a",&["b"])),("b".into(),package("b",&[]))]);assert!(order(&p,&[]).unwrap().is_empty());assert_eq!(order(&p,&["a".into()]).unwrap(),["b","a"]);assert!(order(&p,&["missing".into()]).is_err());}
 #[test]fn cycles_are_rejected_before_any_library_is_loaded(){let p=BTreeMap::from([("a".into(),package("a",&["b"])),("b".into(),package("b",&["a"]))]);assert!(order(&p,&["a".into()]).unwrap_err().contains("cycle"));}
}

// A process selects its mod set before creating graphics/audio workers. Changes
// require a restart; workers therefore never observe a half-swapped world.
struct Active{ordered:Vec<Package>,roots:BTreeMap<String,PathBuf>,stock_roots:BTreeMap<String,PathBuf>,capabilities:BTreeSet<String>,queries:Vec<(unsafe extern "C" fn(u32,*const f64,*mut f64)->bool,std::sync::Arc<LibraryLifetime>)>,services:BTreeMap<String,Loaded>}
#[cfg(not(target_os="ios"))]
static ACTIVE:std::sync::OnceLock<Active>=std::sync::OnceLock::new();
#[cfg(target_os="ios")]
static ACTIVE:std::sync::RwLock<Option<Active>>=std::sync::RwLock::new(None);

fn with_active<T>(f:impl FnOnce(&Active)->T)->Option<T>{
 #[cfg(not(target_os="ios"))] {ACTIVE.get().map(f)}
 #[cfg(target_os="ios")] {ACTIVE.read().ok()?.as_ref().map(f)}
}
pub(crate) fn active_package_root(id:&str)->Option<PathBuf>{
 with_active(|active|active.stock_roots.get(id).cloned()).flatten()
}
pub(crate) fn provides(capability:&str)->bool{with_active(|s|s.capabilities.contains(capability)).unwrap_or(false)}
pub(crate) fn query(kind:u32,input:[f64;4])->Option<[f64;4]>{
 with_active(|active|{
 for (query,_) in active.queries.iter().rev(){let mut out=[0.;4];if unsafe{query(kind,input.as_ptr(),out.as_mut_ptr())}&&out.iter().all(|x|x.is_finite()){return Some(out);}}
 None}).flatten()
}
impl Manager {
 pub fn activate(&mut self)->Result<(),String>{
  let roots:BTreeMap<_,_>=self.selected.iter().map(|id|(id.clone(),self.available[id].root.clone())).collect();
  #[cfg(not(target_os="ios"))]
  if let Some(services)=with_active(|active|(active.roots==roots).then(||active.services.clone())).flatten() {
    for m in &mut self.loaded { *m=services[&m.package.id].clone(); } return Ok(());
  }
  #[cfg(not(target_os="ios"))]
  if ACTIVE.get().is_some(){return Err("Changing the loaded mod set requires restarting Mirror".into());}
  for module in &mut self.loaded{if module.package.exports.contains("Mod.Activate"){module.call(&WORLD_API,std::ptr::null_mut(),"Mod.Activate",&Value::Null)?;}}
  let queries=self.loaded.iter().filter_map(|p|{let n=p.native.lock().unwrap();unsafe{(*n.api).query}.map(|q|(q,n.library.clone()))}).collect();
  let services=self.loaded.iter().map(|p|(p.package.id.clone(),p.clone())).collect();
  let capabilities=self.selected.iter().flat_map(|id|self.available[id].capabilities.iter().cloned()).collect();
  let stock_roots = roots.iter().filter(|(id,_)|self.available[*id].stock).map(|(id,path)|(id.clone(),path.clone())).collect();
  let ordered=self.selected.iter().map(|id|self.available[id].clone()).collect();
  let active=Active{ordered,roots,stock_roots,capabilities,queries,services};
  #[cfg(target_os="ios")] { *ACTIVE.write().map_err(|_|"Mod registry unavailable")?=Some(active); }
  #[cfg(not(target_os="ios"))] { ACTIVE.set(active).map_err(|_|"Concurrent mod activation")?; }
  Ok(())
 }
 pub fn content_root(&self,id:&str)->Option<PathBuf>{self.package_root(id).map(|p|p.join("Assets"))}
}
unsafe extern "C" fn host_service(_context:*mut c_void,hook:Slice,input:Slice,out:*mut Buffer)->i32{
 let result=std::panic::catch_unwind(||->Result<Value,String>{
  let hook=std::str::from_utf8(unsafe{hook.bytes()}).map_err(|e|e.to_string())?;
  let input:Value=serde_json::from_slice(unsafe{input.bytes()}).map_err(|e|e.to_string())?;
  match hook{"Mirror.TerrainHeight"=>{let point=crate::audio::vector(&input)?;Ok(json!(crate::terrain::height(point)))},
  "Mirror.Invoke"=>{
   let host=unsafe{(_context as *mut crate::host::Host).as_mut()}.ok_or("Host calls require an active System callback")?;
   let parent=host.active_audicle;host.active_audicle=input["audicle"].as_u64();
   let result=host.invoke(input["hook"].as_str().ok_or("SDK hook name")?,input["input"].clone());host.active_audicle=parent;result
  },
  "Mirror.Trace"=>{
   let host=unsafe{(_context as *mut crate::host::Host).as_mut()}.ok_or("trace requires active Host")?;
   let p=crate::audio::vector(&input["position"])?;let d=crate::audio::vector(&input["direction"])?;let distance=input["distance"].as_f64().ok_or("trace distance")?;
   Ok(host.theatre.venue.as_ref().and_then(|v|v.trace_local(p,d,distance)).map_or(Value::Null,|h|json!({"position":h.position,"normal":h.normal,"distance":h.distance})))
  },_=>Err(format!("unsupported Mirror SDK service {hook}"))}
 });
 let(status,bytes)=match result{Ok(Ok(v))=>(0,serde_json::to_vec(&v).unwrap()),Ok(Err(e))=>(1,e.into_bytes()),Err(_)=>(1,b"Mirror SDK service panicked".to_vec())};
 if !out.is_null(){unsafe{*out=Buffer::new(bytes);}}status
}
static WORLD_API:HostApi=HostApi{abi:ABI_VERSION,invoke:host_service,free_buffer:mirror_mod_api::free_buffer};
impl Manager{
 pub fn call(&mut self,id:&str,hook:&str,input:&Value)->Result<Value,String>{
  self.loaded.iter_mut().find(|p|p.package.id==id).ok_or_else(||format!("mod {id} is not enabled"))?.call(&WORLD_API,std::ptr::null_mut(),hook,input)
 }
}
pub(crate) fn call_selected(id:&str,hook:&str,input:&Value)->Result<Value,String>{
 if let Some(mut service)=with_active(|a|a.services.get(id).cloned()).flatten(){return service.call(&WORLD_API,std::ptr::null_mut(),hook,input);}
 let root=std::env::var_os("WORMWOOD_ASSET_ROOT").map(PathBuf::from).unwrap_or_else(||PathBuf::from(env!("CARGO_MANIFEST_DIR")));
 let mut manager=Manager::from_root(&root)?;manager.call(id,hook,input)
}

pub(crate) fn patch_document(root:&Path,target:&str,value:Value)->Result<Value,String>{
 let mut value=value;
 if let Some(services)=with_active(|a|a.ordered.iter().filter_map(|p|a.services.get(&p.id).cloned()).collect::<Vec<_>>()){
    for mut module in services{if let Some(hook)=module.package.document_hooks.get(target).cloned(){value=module.call(&WORLD_API,std::ptr::null_mut(),&hook,&value)?;}}return Ok(value);
 }
 let mut manager=Manager::from_root(root)?;
 for module in &mut manager.loaded{if let Some(hook)=module.package.document_hooks.get(target).cloned(){value=module.call(&WORLD_API,std::ptr::null_mut(),&hook,&value)?;}}Ok(value)
}

impl Manager{
 pub(crate) fn call_host(&mut self,id:&str,hook:&str,input:&Value,context:*mut c_void)->Result<Value,String>{
  self.loaded.iter_mut().find(|p|p.package.id==id).ok_or_else(||format!("mod {id} is not enabled"))?.call(&WORLD_API,context,hook,input)
 }
}

/// Load declarative System extensions only from explicitly selected packages.
/// Libraries cannot replace a built-in System or bypass the Host call graph.
impl Manager {
 pub(crate) fn system_extensions(&self)->Result<Vec<(String,Value,Value)>,String>{
  let mut result=Vec::new();for module in &self.loaded{result.extend(module.package.system_extensions()?);}Ok(result)
 }
}

pub(crate) fn inventory(roots:&[PathBuf])->Result<BTreeMap<String,Package>,String>{
  let mut available=BTreeMap::new();
  for root in roots{
   if !root.exists(){continue;}
   let dirs=if root.join("mod.json").is_file(){vec![root.clone()]}else{std::fs::read_dir(root).map_err(|e|e.to_string())?.filter_map(Result::ok).map(|e|e.path()).filter(|p|p.join("mod.json").is_file()).collect()};
   for root in dirs{let p=Package::read(&root)?;if available.insert(p.id.clone(),p).is_some(){return Err("duplicate installed mod id".into());}}
  }
 Ok(available)
}
fn selection(root:&Path)->Result<(Vec<PathBuf>,Vec<String>),String>{
  let mut roots=vec![root.join("Mods")];if let Some(paths)=std::env::var_os("MIRROR_MOD_PATH"){roots.extend(std::env::split_paths(&paths));}
  let selected=if let Ok(value)=std::env::var("MIRROR_MODS"){value.split(',').filter(|s|!s.is_empty()).map(str::to_owned).collect()}
   else if crate::platform_profile::CURRENT.touch() || std::env::var_os("MIRROR_INSTANCE_ID").is_some() {
    crate::instances::get(&crate::instances::active_id()?)?.enabled
   }else{let p=root.join("Mods/enabled.json");if p.is_file(){let v=read_metadata(&p)?;if v["schema_version"]!=1{return Err("unsupported mod selection schema".into());}names(&v,"enabled")?}else{Vec::new()}};
  if selected.iter().any(|s|!id(s)){return Err("invalid enabled mod id".into());}Ok((roots,selected))
}
/// Metadata only: do not execute any native code during intent inspection.
pub(crate) fn selected_metadata(root:&Path)->Result<Vec<Package>,String>{

 let (roots,selected)=selection(root)?;let available=inventory(&roots)?;
 Ok(trusted_order(&available,&selected)?.iter().map(|id|available[id].clone()).collect())
}

impl Package{pub(crate) fn system_extensions(&self)->Result<Vec<(String,Value,Value)>,String>{
  let mut result=Vec::new();
  for entry in &self.systems {
   let relative=Path::new(entry["contract"].as_str().ok_or("mod System contract path")?);
   if relative.is_absolute()||relative.components().any(|c|!matches!(c,std::path::Component::Normal(_))){return Err("mod contract must be package relative".into());}
   let path=self.root.join(relative).mirror_canonicalize().map_err(|e|e.to_string())?;
   if !path.starts_with(&self.root){return Err("mod contract escapes package".into());}
   let bytes=std::fs::read(path).map_err(|e|e.to_string())?;
   if bytes.len()>MAX_MANIFEST{return Err("mod contract exceeds limit".into());}
   let contract:Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
   let system=contract["system"].as_str().ok_or("mod System name")?;
   let signatures=entry["functions"].as_object().ok_or("mod function signatures")?;
   for name in signatures.keys(){if !self.exports.contains(&format!("{system}.{name}")){return Err(format!("mod {} does not export {system}.{name}",self.id));}}
   let metadata=json!({"layer":contract["layer"],"functions":signatures});
   result.push((self.id.clone(),contract,metadata));
  }Ok(result)
}}

/// Selected native packages may ship ordinary VST3 bundles plus a bounded inline
/// presentation identifier. Discovery runs on the control thread; DSP stays in
/// the existing native VST3 host, never in the JSON mod-call path.
pub(crate) fn workstation_plugins(root:&Path)->Result<Value,String>{
 let mut groups=Vec::new();
 let selected=if let Some(selected)=with_active(|a|a.ordered.clone()){selected}else{selected_metadata(root)?};
 for package in selected {
  if !package.capabilities.contains("workstation-plugins"){continue;}
  for entry in &package.workstation_plugins {
   let path=package.asset(Path::new(entry["asset_root"].as_str().ok_or("mod plugin asset root")?))?;
   if !path.is_dir(){return Err("mod plugin asset root must be a directory".into());}
   if entry["inline"].as_str()!=Some("color-distortion"){return Err("unsupported mod plugin inline presentation".into());}
   let ids=entry["plugin_ids"].as_array().filter(|a|!a.is_empty()&&a.len()<=16).ok_or("mod plugin class IDs")?;
   if !ids.iter().all(|id|id.as_str().is_some_and(|s|s.len()==32&&s.bytes().all(|c|c.is_ascii_hexdigit()))){return Err("invalid mod VST3 class ID".into());}
   groups.push(json!({"root":path,"plugin_ids":ids,"inline":"color-distortion","mod_id":package.id}));
  }
 }
 Ok(json!(groups))
}

#[cfg(test)] mod workstation_package_tests {
 use super::*;
 #[test] fn only_selected_packages_supply_bounded_workstation_roots(){
  let root=std::env::temp_dir().join(format!("color-mod-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
  let package=root.join("Mods/color");std::fs::create_dir_all(package.join("Assets/Plugins")).unwrap();
  let mut manifest=json!({"schema_version":1,"api_version":1,"id":"color","name":"Color","version":"1","libraries":{crate::platform_runtime::library_target():"lib/test.dylib"},"dependencies":[],"exports":[],"capabilities":["workstation-plugins"],"workstation_plugins":[{"asset_root":"Plugins","plugin_ids":["4D697261436F6C6F7244697374303031"],"inline":"color-distortion"}]});
  std::fs::write(package.join("mod.json"),manifest.to_string()).unwrap();
  assert_eq!(workstation_plugins(&root).unwrap(),json!([]));
  std::fs::write(root.join("Mods/enabled.json"),json!({"schema_version":1,"enabled":["color"]}).to_string()).unwrap();
  let groups=workstation_plugins(&root).unwrap();assert_eq!(groups.as_array().unwrap().len(),1);assert_eq!(groups[0]["inline"],"color-distortion");
  manifest["workstation_plugins"][0]["asset_root"]=json!("../outside");std::fs::write(package.join("mod.json"),manifest.to_string()).unwrap();
  assert!(workstation_plugins(&root).is_err());std::fs::remove_dir_all(root).unwrap();
 }
}
