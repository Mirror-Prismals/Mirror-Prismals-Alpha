use mirror_mod_api::{Buffer,HostApi,Slice};
use std::ffi::c_void;
use serde_json::Value;
thread_local!{static CONTEXT:std::cell::Cell<(*const HostApi,*mut c_void)>=const{std::cell::Cell::new((std::ptr::null(),std::ptr::null_mut()))};}
pub(crate) fn enter<T>(api:*const HostApi,context:*mut c_void,call:impl FnOnce()->T)->T{
 struct Reset((*const HostApi,*mut c_void));impl Drop for Reset{fn drop(&mut self){CONTEXT.with(|v|v.set(self.0));}}
 let old=CONTEXT.with(|v|v.replace((api,context)));let _reset=Reset(old);call()
}
pub(crate) fn invoke(hook:&str,input:Value)->Result<Value,String>{CONTEXT.with(|c|unsafe{
 let(api,context)=c.get();if api.is_null(){return Err("Mirror SDK context is not available".into());}
 let bytes=serde_json::to_vec(&input).map_err(|e|e.to_string())?;let mut out=Buffer::empty();
 let status=((*api).invoke)(context,Slice::new(hook.as_bytes()),Slice::new(&bytes),&mut out);
 if out.len>out.capacity||out.len>128*1024*1024||(out.len>0&&out.data.is_null()){return Err("invalid Mirror SDK response".into());}
 let bytes=if out.len==0{vec![]}else{std::slice::from_raw_parts(out.data,out.len).to_vec()};((*api).free_buffer)(out);
 if status!=0{return Err(String::from_utf8_lossy(&bytes).into());}serde_json::from_slice(&bytes).map_err(|e|e.to_string())
})}
