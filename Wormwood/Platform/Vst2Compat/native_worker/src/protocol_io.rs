//! Keep native plug-in logging off the framed response stream.
#[cfg(windows)]
mod windows {
    use std::{ffi::c_void, fs::File, io, os::windows::io::FromRawHandle};

    type Handle = *mut c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> Handle;
        fn GetStdHandle(kind: u32) -> Handle;
        fn SetStdHandle(kind: u32, handle: Handle) -> i32;
        fn DuplicateHandle(
            source: Handle,
            handle: Handle,
            target: Handle,
            duplicate: *mut Handle,
            access: u32,
            inherit: i32,
            options: u32,
        ) -> i32;
    }

    unsafe extern "C" {
        fn _dup2(source: i32, destination: i32) -> i32;
    }

    pub(crate) fn protocol_output() -> io::Result<File> {
        const STDOUT: u32 = (-11i32) as u32;
        const STDERR: u32 = (-12i32) as u32;
        const SAME_ACCESS: u32 = 2;
        // The original pipe gets a private owner before both stdout APIs
        // are redirected to stderr.
        unsafe {
            let current = GetCurrentProcess();
            let mut pipe = std::ptr::null_mut();
            if DuplicateHandle(
                current,
                GetStdHandle(STDOUT),
                current,
                &mut pipe,
                0,
                0,
                SAME_ACCESS,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let pipe = File::from_raw_handle(pipe);
            let stderr = GetStdHandle(STDERR);
            if _dup2(2, 1) != 0 {
                return Err(io::Error::other(
                    "Could not redirect the CRT stdout descriptor",
                ));
            }
            if SetStdHandle(STDOUT, stderr) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(pipe)
        }
    }
}

#[cfg(windows)]
pub(crate) use windows::protocol_output;

#[cfg(target_os = "macos")]
pub(crate) fn protocol_output() -> std::io::Result<std::fs::File> {
    use std::{io, os::fd::AsFd};

    unsafe extern "C" {
        fn dup2(source: i32, destination: i32) -> i32;
    }

    let pipe = io::stdout().as_fd().try_clone_to_owned()?;
    // Standard descriptors 1 and 2 belong to this isolated process.
    if unsafe { dup2(2, 1) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(pipe.into())
}
