//! Per-call SDK facade. The mod owns its state; Mirror owns Entities and Audicles.
use crate::{audio::*,theatre::Venue};
use serde_json::{json,Value};
use std::{path::{Path,PathBuf},sync::Arc};
pub(crate) struct Theatre{pub origin:V,pub venue:Option<Arc<Venue>>}
impl Theatre{pub fn world(&self,p:V)->V{add(self.origin,p)}pub fn local(&self,p:V)->V{sub(p,self.origin)}}
pub(crate) struct Host<'a>{pub active_audicle:Option<u64>,pub theatre:Theatre,pub monastery:&'a crate::base_system::layer_five::monastery_system::State,root:PathBuf,output:PathBuf}
impl<'a> Host<'a>{
 pub(crate) fn new(root:PathBuf,context:&Value,venue:Option<Arc<Venue>>,monastery:&'a crate::base_system::layer_five::monastery_system::State)->Result<Self,String>{
  Ok(Self{active_audicle:context["audicle"].as_u64(),theatre:Theatre{origin:vector(&context["origin"])?,venue},root,output:PathBuf::from(context["output"].as_str().ok_or("mod save directory")?),monastery})
 }
 pub fn root(&self)->&Path{&self.root}pub fn output_root(&self)->&Path{&self.output}
 pub fn invoke(&mut self,hook:&str,input:Value)->Result<Value,String>{crate::bridge::invoke("Mirror.Invoke",json!({"hook":hook,"input":input,"audicle":self.active_audicle}))}
}
