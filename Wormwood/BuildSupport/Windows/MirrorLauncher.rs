//! Native Explorer entry point. Keep the engine and DLLs together in bin/.
//! The engine can use either a bundled JACK2 runtime or the user's installation.
#![windows_subsystem = "windows"]
use std::{
    env, fs, io,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
};

fn launch() -> io::Result<i32> {
    let executable = env::current_exe()?;
    let root = executable.parent().ok_or(io::ErrorKind::NotFound)?;
    let bin = root.join("bin");
    let assets = root.join("assets");
    let audio = bin.join("audio");
    let local = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?);
    let data = local.join("MirrorPrismals");
    let user = env::var_os("WORMWOOD_USER_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| data.join("USER"));
    let output = env::var_os("WORMWOOD_OUTPUT_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| data.join("Diagnostics"));
    fs::create_dir_all(&user)?;
    fs::create_dir_all(&output)?;
    let mut paths = vec![bin.clone(), audio.clone()];
    paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    let mut child = Command::new(bin.join("Mirror.exe"));
    child
        .current_dir(&assets)
        .creation_flags(0x08000000) // CREATE_NO_WINDOW for the CLI-capable engine
        .env("WORMWOOD_ASSET_ROOT", &assets)
        .env("WORMWOOD_USER_ROOT", user)
        .env("WORMWOOD_OUTPUT_ROOT", &output)
        .env("WORMWOOD_WEBGPU_LIBRARY", bin.join("wgpu_native.dll"))
        .env("WORMWOOD_GLFW_LIBRARY", bin.join("glfw3.dll"))
        .env("WORMWOOD_VULKAN_LIBRARY", "vulkan-1.dll")
        .env("PATH", env::join_paths(paths).map_err(io::Error::other)?);
    for (key, fallback) in [
        (
            "HOME",
            PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default()),
        ),
        ("XDG_DATA_HOME", local),
    ] {
        if env::var_os(key).is_none() {
            child.env(key, fallback);
        }
    }
    // The engine treats these overrides as authoritative. In a package without
    // bundled JACK2, leave them unset so it can discover the system installation.
    for (key, path) in [
        ("WORMWOOD_JACK_LIBRARY", audio.join("libjack64.dll")),
        ("WORMWOOD_JACKD", audio.join("jackd.exe")),
    ] {
        if env::var_os(key).is_none() && path.is_file() {
            child.env(key, path);
        }
    }
    // Optional private device preference. A public build has no machine-specific default.
    if [
        "WORMWOOD_JACK_SERVER",
        "WORMWOOD_JACK_OUTPUT",
        "WORMWOOD_JACK_DEFAULT_OUTPUT",
    ]
    .iter()
    .all(|key| env::var_os(key).is_none())
    {
        if let Ok(device) = fs::read_to_string(root.join("audio-default.txt")) {
            if !device.trim().is_empty() {
                child.env("WORMWOOD_JACK_DEFAULT_OUTPUT", device.trim());
            }
        }
    }
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.is_empty() {
        child.args(["--new-session", "WebGPU"]);
    } else {
        child.args(&args);
    }
    let log = output.join("Mirror-launch.log");
    let file = fs::File::create(&log)?;
    child
        .stdout(Stdio::from(file.try_clone()?))
        .stderr(Stdio::from(file));
    let status = child.status()?;
    if !status.success() {
        use io::Write;
        writeln!(
            fs::OpenOptions::new().append(true).open(&log)?,
            "\nMirror engine exit {status}"
        )?;
    }
    Ok(status.code().unwrap_or(1))
}
fn main() {
    match launch() {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            #[link(name = "user32")]
            extern "system" {
                fn MessageBoxW(
                    hwnd: usize,
                    text: *const u16,
                    caption: *const u16,
                    kind: u32,
                ) -> i32;
            }
            let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
            unsafe {
                MessageBoxW(
                    0,
                    wide(&format!("Could not launch Mirror.\n{err}")).as_ptr(),
                    wide("Mirror").as_ptr(),
                    16,
                );
            }
            std::process::exit(1);
        }
    }
}
