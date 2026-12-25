//! The title and the new world use separate GLFW windows. Keep a responsive
//! native status window during the gap, without touching GLFW off its thread.
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(windows)]
use std::time::{Duration, Instant};
static WAITING: AtomicBool = AtomicBool::new(false);

pub(crate) struct Loading(Option<std::thread::JoinHandle<()>>);

pub(crate) fn start() -> Loading {
    use crate::platform_profile::{CURRENT, Target};
    if CURRENT != Target::Windows || WAITING.swap(true, Ordering::AcqRel) {
        return Loading(None);
    }
    let thread = std::thread::Builder::new()
        .name("mirror-loading".into())
        .spawn(|| {
            if let Err(err) = unsafe { show_status() } {
                eprintln!("Mirror loading window unavailable: {err}");
            }
        });
    if thread.is_err() {
        presented();
    }
    Loading(thread.ok())
}
pub(crate) fn presented() {
    if WAITING.load(Ordering::Relaxed) {
        WAITING.store(false, Ordering::Release);
    }
}
impl Drop for Loading {
    fn drop(&mut self) {
        if let Some(thread) = self.0.take() {
            presented();
            let _ = thread.join();
        }
    }
}

// A runtime profile check alone still tries to link the Win32 loader on WASI.
#[cfg(not(windows))]
unsafe fn show_status() -> Result<(), libloading::Error> { Ok(()) }

#[cfg(windows)]
unsafe fn show_status() -> Result<(), libloading::Error> {
    // Match the native pointer width for HWND, WPARAM and LPARAM.
    type H = isize;
    #[repr(C)]
    struct Msg {
        window: H,
        message: u32,
        wparam: usize,
        lparam: H,
        time: u32,
        x: i32,
        y: i32,
        private: u32,
    }
    let user = libloading::Library::new("user32.dll")?;
    macro_rules! api {
        ($name:literal, ($($arg:ty),*) -> $ret:ty) => {
            *user.get::<unsafe extern "system" fn($($arg),*) -> $ret>(concat!($name,"\0").as_bytes())?
        }
    }
    let create = api!("CreateWindowExW",(u32,*const u16,*const u16,u32,i32,i32,i32,i32,H,H,H,H)->H);
    let metric = api!("GetSystemMetrics",(i32)->i32);
    let set_text = api!("SetWindowTextW",(H,*const u16)->i32);
    let peek = api!("PeekMessageW",(*mut Msg,H,u32,u32,u32)->i32);
    let dispatch = api!("DispatchMessageW",(*const Msg)->H);
    let destroy = api!("DestroyWindow",(H)->i32);
    let valid = api!("IsWindow",(H)->i32);
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    // STATIC, centered text, popup with border, no activation or focus theft.
    let hwnd = create(
        0x08040000,
        wide("STATIC").as_ptr(),
        wide("Mirror   /   Opening world").as_ptr(),
        0x90800201,
        (metric(0) - 420) / 2,
        (metric(1) - 92) / 2,
        420,
        92,
        0,
        0,
        0,
        0,
    );
    if hwnd == 0 {
        eprintln!("Loading window: {}", std::io::Error::last_os_error());
        return Ok(());
    }
    let start = Instant::now();
    let mut last = 0;
    let mut msg: Msg = std::mem::zeroed();
    while WAITING.load(Ordering::Acquire) && valid(hwnd) != 0 {
        while peek(&mut msg, 0, 0, 0, 1) != 0 {
            dispatch(&msg);
        }
        let seconds = start.elapsed().as_secs();
        if seconds != last {
            last = seconds;
            set_text(
                hwnd,
                wide(&format!("Mirror   /   Opening world    {seconds}s")).as_ptr(),
            );
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    destroy(hwnd);
    Ok(())
}
