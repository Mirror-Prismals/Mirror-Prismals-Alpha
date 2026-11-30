//! Win32 editor hosting on the worker thread that owns the plug-in instance.
//! The worker runs one plug-in, so its window callbacks share thread-local state.

use std::{
    cell::Cell,
    ffi::c_void,
    io,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};

type Handle = *mut c_void;

#[repr(C)]
struct WindowClass {
    style: u32,
    procedure: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    name: *const u16,
}

#[repr(C)]
#[derive(Default)]
struct WindowRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Default)]
struct Message {
    window: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    x: i32,
    y: i32,
    private: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct EditorRect {
    top: i16,
    left: i16,
    bottom: i16,
    right: i16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn UnregisterClassW(name: *const u16, instance: Handle) -> i32;
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: *const c_void,
    ) -> Handle;
    fn DefWindowProcW(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize;
    fn DestroyWindow(window: Handle) -> i32;
    fn ShowWindow(window: Handle, command: i32) -> i32;
    fn SetForegroundWindow(window: Handle) -> i32;
    fn AdjustWindowRectEx(rect: *mut WindowRect, style: u32, menu: i32, ex_style: u32) -> i32;
    fn SetWindowPos(
        window: Handle,
        after: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    fn PeekMessageW(message: *mut Message, window: Handle, min: u32, max: u32, flags: u32) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
}

const CLASS_NAME: &str = "MirrorVst2Editor";
const WS_CAPTION: u32 = 0x00c0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_MINIMIZEBOX: u32 = 0x0002_0000;
const WINDOW_STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
const CW_USEDEFAULT: i32 = i32::MIN;
const SW_SHOW: i32 = 5;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const PM_REMOVE: u32 = 0x0001;
const WM_CLOSE: u32 = 0x0010;
const WM_NCDESTROY: u32 = 0x0082;
const EDIT_GET_RECT: i32 = 13;
const EDIT_OPEN: i32 = 14;
const EDIT_CLOSE: i32 = 15;
const EDIT_IDLE: i32 = 19;
const IDLE_INTERVAL: Duration = Duration::from_millis(15);

#[derive(Clone, Copy, Default)]
struct Signals {
    open: bool,
    close: bool,
    destroyed: bool,
    resize: Option<[i32; 2]>,
}

thread_local! {
    static SIGNALS: Cell<Signals> = const { Cell::new(Signals {
        open: false, close: false, destroyed: false, resize: None,
    }) };
}

fn valid_size(width: i32, height: i32) -> bool {
    (1..=8192).contains(&width) && (1..=8192).contains(&height)
}

/// Called by audioMasterSizeWindow. Defer SetWindowPos until control returns
/// from the plug-in so Win32 resize messages cannot reenter its dispatcher here.
pub(super) fn request_resize(width: i32, height: isize) -> bool {
    let Ok(height) = i32::try_from(height) else {
        return false;
    };
    if !valid_size(width, height) {
        return false;
    }
    SIGNALS.with(|state| {
        let mut signals = state.get();
        if !signals.open || signals.close || signals.destroyed {
            return false;
        }
        signals.resize = Some([width, height]);
        state.set(signals);
        true
    })
}

fn take_resize() -> Option<[i32; 2]> {
    SIGNALS.with(|state| {
        let mut signals = state.get();
        let dimensions = signals.resize.take();
        state.set(signals);
        dimensions
    })
}

unsafe extern "system" fn window_proc(
    window: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    if matches!(message, WM_CLOSE | WM_NCDESTROY) {
        SIGNALS.with(|state| {
            let mut signals = state.get();
            signals.close = true;
            signals.destroyed |= message == WM_NCDESTROY;
            state.set(signals);
        });
        if message == WM_CLOSE {
            // The next pump closes the plug-in while its parent HWND is alive.
            return 0;
        }
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

struct Window {
    handle: Handle,
    instance: Handle,
    class_name: Vec<u16>,
}

impl Window {
    fn new(title: &str) -> Result<Self, String> {
        let title: Vec<u16> = title
            .encode_utf16()
            .map(|unit| if unit == 0 { 0xfffd } else { unit })
            .chain(std::iter::once(0))
            .collect();
        let class_name: Vec<u16> = CLASS_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let instance = GetModuleHandleW(null());
            if instance.is_null() {
                return Err(format!("Get editor module: {}", io::Error::last_os_error()));
            }
            let class = WindowClass {
                style: 0,
                procedure: window_proc,
                class_extra: 0,
                window_extra: 0,
                instance,
                icon: null_mut(),
                cursor: null_mut(),
                background: null_mut(),
                menu: null(),
                name: class_name.as_ptr(),
            };
            if RegisterClassW(&class) == 0 {
                return Err(format!(
                    "Register editor class: {}",
                    io::Error::last_os_error()
                ));
            }
            let handle = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WINDOW_STYLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                640,
                480,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if handle.is_null() {
                let error = io::Error::last_os_error();
                UnregisterClassW(class_name.as_ptr(), instance);
                return Err(format!("Create editor window: {error}"));
            }
            Ok(Self {
                handle,
                instance,
                class_name,
            })
        }
    }

    fn resize(&self, width: i32, height: i32) {
        if !valid_size(width, height) {
            return;
        }
        let mut rect = WindowRect {
            right: width,
            bottom: height,
            ..Default::default()
        };
        unsafe {
            if AdjustWindowRectEx(&mut rect, WINDOW_STYLE, 0, 0) != 0 {
                SetWindowPos(
                    self.handle,
                    null_mut(),
                    0,
                    0,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    fn show(&self) -> Result<(), String> {
        unsafe {
            ShowWindow(self.handle, SW_SHOW);
            // The first ShowWindow can inherit a hidden worker startup state.
            if SetWindowPos(
                self.handle,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_SHOWWINDOW,
            ) == 0
            {
                return Err(format!(
                    "Show editor window: {}",
                    io::Error::last_os_error()
                ));
            }
            SetForegroundWindow(self.handle);
        }
        Ok(())
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if !SIGNALS.with(|state| state.get().destroyed) {
                DestroyWindow(self.handle);
            }
            UnregisterClassW(self.class_name.as_ptr(), self.instance);
        }
    }
}

#[derive(Default)]
pub(super) struct Editor {
    window: Option<Window>,
    last_idle: Option<Instant>,
}

impl Editor {
    pub(super) fn is_open(&self) -> bool {
        self.window.is_some()
    }

    pub(super) fn toggle(
        &mut self,
        title: &str,
        mut dispatch: impl FnMut(i32, *mut c_void) -> isize,
    ) -> Result<bool, String> {
        if self.is_open() {
            self.hide(dispatch);
            return Ok(false);
        }
        let window = Window::new(title)?;
        SIGNALS.with(|state| {
            state.set(Signals {
                open: true,
                ..Default::default()
            })
        });
        let handle = window.handle;
        self.window = Some(window);
        dispatch(EDIT_OPEN, handle);
        let mut rect = null::<EditorRect>();
        dispatch(EDIT_GET_RECT, (&mut rect as *mut *const EditorRect).cast());
        let requested = take_resize().or_else(|| {
            // The VST2 rectangle is owned by the same plug-in instance that was
            // just called. An invalid pointer can only fault this worker.
            let rect = unsafe { rect.as_ref()? };
            Some([
                i32::from(rect.right) - i32::from(rect.left),
                i32::from(rect.bottom) - i32::from(rect.top),
            ])
        });
        let window = self.window.as_ref().unwrap();
        if let Some([width, height]) = requested {
            window.resize(width, height);
        }
        if let Err(error) = window.show() {
            self.hide(dispatch);
            return Err(error);
        }
        self.last_idle = None;
        Ok(true)
    }

    pub(super) fn hide(&mut self, mut dispatch: impl FnMut(i32, *mut c_void) -> isize) {
        if self.window.is_some() {
            dispatch(EDIT_CLOSE, null_mut());
            self.destroy();
        }
    }

    pub(super) fn pump(&mut self, mut dispatch: impl FnMut(i32, *mut c_void) -> isize) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let mut message = Message::default();
        for _ in 0..128 {
            unsafe {
                if PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if SIGNALS.with(|state| state.get().close) {
            self.hide(dispatch);
            return;
        }
        if let Some([width, height]) = take_resize() {
            window.resize(width, height);
        }
        let now = Instant::now();
        if self
            .last_idle
            .is_none_or(|last| now.duration_since(last) >= IDLE_INTERVAL)
        {
            self.last_idle = Some(now);
            dispatch(EDIT_IDLE, null_mut());
        }
    }

    fn destroy(&mut self) {
        drop(self.window.take());
        SIGNALS.with(|state| state.set(Signals::default()));
        self.last_idle = None;
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        if self.window.is_some() {
            self.destroy();
        }
    }
}
