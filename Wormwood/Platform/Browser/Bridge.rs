//! Worker entry runs the existing application and declared System startup.
use crate::workstation::project::BrowserApplyError;

#[link(wasm_import_module = "mirror_browser")]
unsafe extern "C" {
    fn save_checkpoint_request() -> u32;
    fn save_checkpoint_result(id: u32, error: *const u8, length: usize, revision: u64);
    fn project_apply_request() -> u32;
    fn project_apply_read(id: u32, offset: isize, output: *mut u8, length: usize) -> isize;
    fn project_apply_commit(id: u32, bytes: *const u8, length: usize) -> i32;
    fn project_apply_result(id: u32, status: u32, error: *const u8, length: usize);
}

/// Browser requests are polled only by the layer-five control step. The import
/// does not reenter the engine or perform file work on an audio callback.
pub(crate) fn checkpoint_request() -> u32 {
    unsafe { save_checkpoint_request() }
}

pub(crate) fn checkpoint_result(id: u32, result: Result<u64, String>) {
    match result {
        Ok(revision) => unsafe { save_checkpoint_result(id, std::ptr::null(), 0, revision) },
        Err(error) => unsafe { save_checkpoint_result(id, error.as_ptr(), error.len(), 0) },
    }
}

pub(crate) fn apply_request() -> u32 {
    unsafe { project_apply_request() }
}

pub(crate) fn read_apply(id:u32)->Result<(u64,Vec<u8>),BrowserApplyError> {
    const LIMIT:usize=64*1024*1024;
    const CHUNK:usize=4*1024*1024;
    let mut header=[0;12];
    if unsafe{project_apply_read(id,-1,header.as_mut_ptr(),header.len())}!=header.len() as isize {
        return Err(BrowserApplyError::Changed);
    }
    let size=u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
    let revision=u64::from_le_bytes(header[4..].try_into().unwrap());
    if !(2..=LIMIT).contains(&size) {return Err(BrowserApplyError::Failed("Invalid desktop project size".into()));}
    let mut bytes=Vec::new();
    bytes.try_reserve_exact(size).map_err(|_|BrowserApplyError::Failed("Not enough memory to open the desktop project".into()))?;
    bytes.resize(size,0);
    for (index,chunk) in bytes.chunks_mut(CHUNK).enumerate(){
        if unsafe{project_apply_read(id,(index*CHUNK) as isize,chunk.as_mut_ptr(),chunk.len())}!=chunk.len() as isize {
            return Err(BrowserApplyError::Changed);
        }
    }
    Ok((revision,bytes))
}

pub(crate) fn commit_apply(id:u32,bytes:&[u8])->Result<(),BrowserApplyError> {
    match unsafe{project_apply_commit(id,bytes.as_ptr(),bytes.len())} {
        0=>Ok(()),
        1=>Err(BrowserApplyError::Changed),
        _=>Err(BrowserApplyError::Failed("Browser storage could not save the desktop project".into())),
    }
}

pub(crate) fn apply_result(id:u32,result:Result<(),BrowserApplyError>) {
    let (status,error)=match &result {
        Ok(())=>(0,""), Err(BrowserApplyError::Busy)=>(1,""), Err(BrowserApplyError::Changed)=>(2,""),
        Err(BrowserApplyError::Failed(error))=>(3,error.as_str()),
    };
    unsafe{project_apply_result(id,status,error.as_ptr(),error.len());}
}

#[unsafe(no_mangle)]
pub extern "C" fn mirror_browser_run()->i32 {
 let args=vec!["--interactive".into(),"planet_surface".into(),"WebGPU".into()];
 match crate::run_cli(&args){Ok(())=>0,Err(e)=>{eprintln!("Mirror browser: {e}");1}}
}

/// The same standalone workstation entry used by desktop DAW-only mode.
#[unsafe(no_mangle)]
pub extern "C" fn mirror_browser_run_daw()->i32 {
 let args=vec!["--workstation".into(),"WebGPU".into()];
 match crate::run_cli(&args){Ok(())=>0,Err(e)=>{eprintln!("Mirror browser DAW: {e}");1}}
}
