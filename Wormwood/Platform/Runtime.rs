//! Process metadata shared by native hosts and the isolated browser game worker.
pub(crate) fn process_id()->u32 {
 #[cfg(not(target_arch="wasm32"))] {std::process::id()}
 // One application owns each worker-local filesystem; no OS PID is exposed.
 #[cfg(target_arch="wasm32")] {1}
}
/// WASI has no symlinks in this application's mounted asset/save trees. Resolve
/// components and verify existence there; native builds retain OS canonicalization.
pub(crate) trait CanonicalPath {
 fn mirror_canonicalize(&self)->std::io::Result<std::path::PathBuf>;
}
impl<T:AsRef<std::path::Path>+?Sized> CanonicalPath for T {
 fn mirror_canonicalize(&self)->std::io::Result<std::path::PathBuf>{
  #[cfg(not(target_arch="wasm32"))] {self.as_ref().canonicalize()}
  #[cfg(target_arch="wasm32")] {
   use std::path::{Component,PathBuf};
   let mut out=PathBuf::new();
   for component in self.as_ref().components(){match component {
    Component::RootDir=>out.push("/"),Component::Normal(name)=>out.push(name),Component::CurDir=>{},
    Component::ParentDir=>{if !out.pop(){return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,"path escapes browser mount"));}},
    _=>return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput,"invalid browser path"))
   }}
   if !out.is_absolute(){return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput,"browser paths must be absolute"));}
   std::fs::metadata(&out)?;Ok(out)
  }
 }
}
