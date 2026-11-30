//! macOS codec adapter. Only file decoding uses OS FFI; all rendering stays in Rust.
use crate::Sample;
use std::{ffi::c_void, os::unix::ffi::OsStrExt, path::Path, ptr};
#[repr(C)]
#[derive(Default)]
struct Format {
    rate: f64,
    id: u32,
    flags: u32,
    bytes_packet: u32,
    frames_packet: u32,
    bytes_frame: u32,
    channels: u32,
    bits: u32,
    reserved: u32,
}
#[repr(C)]
struct Buffer {
    channels: u32,
    size: u32,
    data: *mut c_void,
}
#[repr(C)]
struct BufferList {
    count: u32,
    buffer: Buffer,
}
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFURLCreateFromFileSystemRepresentation(
        allocator: *const c_void,
        path: *const u8,
        len: isize,
        is_dir: u8,
    ) -> *const c_void;
    fn CFRelease(object: *const c_void);
}
#[link(name = "AudioToolbox", kind = "framework")]
extern "C" {
    fn ExtAudioFileOpenURL(url: *const c_void, file: *mut *mut c_void) -> i32;
    fn ExtAudioFileDispose(file: *mut c_void) -> i32;
    fn ExtAudioFileGetProperty(
        file: *mut c_void,
        id: u32,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    fn ExtAudioFileSetProperty(file: *mut c_void, id: u32, size: u32, data: *const c_void) -> i32;
    fn ExtAudioFileRead(file: *mut c_void, frames: *mut u32, data: *mut BufferList) -> i32;
}
struct File(*mut c_void);
impl Drop for File {
    fn drop(&mut self) {
        unsafe {
            ExtAudioFileDispose(self.0);
        }
    }
}
pub fn load(path: &Path) -> Result<Sample, String> {
    // SAFETY: all C structs mirror the macOS SDK definitions; pointers remain live for each call.
    unsafe {
        let path_bytes = path.as_os_str().as_bytes();
        let url = CFURLCreateFromFileSystemRepresentation(
            ptr::null(),
            path_bytes.as_ptr(),
            path_bytes.len() as isize,
            0,
        );
        if url.is_null() {
            return Err("Could not open audio URL".into());
        }
        let mut raw = ptr::null_mut();
        let status = ExtAudioFileOpenURL(url, &mut raw);
        CFRelease(url);
        if status != 0 || raw.is_null() {
            return Err(format!("Could not decode audio ({status})"));
        }
        let file = File(raw);
        let mut format = Format::default();
        let mut size = std::mem::size_of::<Format>() as u32;
        if ExtAudioFileGetProperty(
            file.0,
            u32::from_be_bytes(*b"ffmt"),
            &mut size,
            &mut format as *mut _ as *mut c_void,
        ) != 0
        {
            return Err("Could not read format".into());
        }
        let mut frames = 0i64;
        size = 8;
        if ExtAudioFileGetProperty(
            file.0,
            u32::from_be_bytes(*b"#frm"),
            &mut size,
            &mut frames as *mut _ as *mut c_void,
        ) != 0
        {
            return Err("Could not read duration".into());
        }
        if !format.rate.is_finite()
            || !(8000.0..=384000.0).contains(&format.rate)
            || format.channels < 1
            || frames < 2
            || frames > 32_000_000
            || frames as f64 > format.rate * 600.
        {
            return Err("Unsupported audio duration/rate/channels".into());
        }
        let channels = if format.channels == 1 { 1 } else { 2 };
        let client = Format {
            rate: format.rate,
            id: u32::from_be_bytes(*b"lpcm"),
            flags: 1 | 8,
            bytes_packet: channels * 4,
            frames_packet: 1,
            bytes_frame: channels * 4,
            channels,
            bits: 32,
            reserved: 0,
        };
        if ExtAudioFileSetProperty(
            file.0,
            u32::from_be_bytes(*b"cfmt"),
            std::mem::size_of::<Format>() as u32,
            &client as *const _ as *const c_void,
        ) != 0
        {
            return Err("Could not convert to PCM".into());
        }
        let mut l = Vec::with_capacity(frames as usize);
        let mut r = Vec::with_capacity(frames as usize);
        let mut buffer = [0.0f32; 8192];
        while l.len() < (frames as usize) {
            let mut count = (frames as usize - l.len()).min(4096) as u32;
            let mut list = BufferList {
                count: 1,
                buffer: Buffer {
                    channels,
                    size: count * channels * 4,
                    data: buffer.as_mut_ptr() as *mut c_void,
                },
            };
            if ExtAudioFileRead(file.0, &mut count, &mut list) != 0 {
                return Err("Audio decode failed".into());
            }
            if count == 0 {
                break;
            }
            if count > 4096 {
                return Err("Invalid decoder frame count".into());
            }
            for i in 0..count as usize {
                l.push(buffer[i * channels as usize]);
                r.push(buffer[i * channels as usize + channels as usize - 1]);
            }
        }
        Sample::new(format.rate, l, r, path.to_string_lossy().into())
    }
}
