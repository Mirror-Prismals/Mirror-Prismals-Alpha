//! Explicit launcher downloads. This module is not called by the game runtime.
//! HTTPS origins, sizes, and checksums are validated before a file is presented.
use serde::Deserialize;
use std::ffi::{CString, c_char};
unsafe extern "C" {
    fn ww_launcher_progress(message: *const c_char, finished: bool) -> i32;
}
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
const CATALOG_URL: &str = "https://mirror.prismals.net/mirror-releases.json";
const MAX_CATALOG: u64 = 128 * 1024;
const MAX_ARCHIVE: u64 = 3 * 1024 * 1024 * 1024;
#[derive(Clone, Debug, Deserialize)]
pub(super) struct Release {
    pub name: String,
    pub version: String,
    platform: String,
    url: String,
    sha256: String,
    bytes: u64,
}
#[derive(Deserialize)]
struct Catalog {
    schema_version: u32,
    downloads: Vec<Release>,
}
fn plain(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
fn safe_url(url: &str) -> bool {
    url.strip_prefix("https://mirror.prismals.net/releases/downloads/")
        .is_some_and(|p| {
            !p.is_empty()
                && p.len() <= 1024
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._/".contains(&b))
                && p.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
                && p.rsplit('/')
                    .next()
                    .is_some_and(|s| s.ends_with(".zip") || s.ends_with(".tar.gz"))
        })
}
fn parse(bytes: &[u8]) -> Result<Vec<Release>, String> {
    if bytes.len() > MAX_CATALOG as usize {
        return Err("Update catalog is too large".into());
    }
    let c: Catalog =
        serde_json::from_slice(bytes).map_err(|_| "The update catalog is not valid JSON")?;
    if c.schema_version != 1 || c.downloads.len() > 128 {
        return Err("Unsupported update catalog".into());
    }
    for r in &c.downloads {
        if !plain(&r.name, 128)
            || !plain(&r.version, 64)
            || !plain(&r.platform, 64)
            || !safe_url(&r.url)
            || r.sha256.len() != 64
            || !r.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            || r.bytes == 0
            || r.bytes > MAX_ARCHIVE
        {
            return Err("Update catalog contains an invalid download".into());
        }
    }
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    Ok(c.downloads
        .into_iter()
        .filter(|r| r.platform == platform)
        .collect())
}
fn stamp() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}
struct Partial(PathBuf);
impl Drop for Partial {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn reserve(path: PathBuf) -> Result<Partial, String> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| e.to_string())?;
    Ok(Partial(path))
}
fn fetch(url: &str, dest: &Path, limit: u64, seconds: u32) -> Result<(), String> {
    let mut child = Command::new("/usr/bin/curl")
        .args([
            "--fail",
            "--silent",
            "--proto",
            "=https",
            "--connect-timeout",
            "15",
            "--max-time",
            &seconds.to_string(),
            "--max-filesize",
            &limit.to_string(),
            "--output",
        ])
        .arg(dest)
        .arg("--url")
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not start the HTTPS download: {e}"))?;
    let message = CString::new(if limit == MAX_CATALOG {
        "Checking for updates…"
    } else {
        "Downloading and verifying the selected release…"
    })
    .unwrap();
    let result = loop {
        if unsafe { ww_launcher_progress(message.as_ptr(), false) } != 0 {
            let _ = child.kill();
            let _ = child.wait();
            break Err("Download cancelled. Nothing was installed or changed.".to_owned());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                break if status.success() {
                    Ok(())
                } else {
                    Err("Could not download from Mirror's release server. Check your connection or try again later.".to_owned())
                };
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(error.to_string());
            }
        }
    };
    unsafe { ww_launcher_progress(message.as_ptr(), true) };
    result?;

    if fs::metadata(dest).map_err(|e| e.to_string())?.len() > limit {
        return Err("Download exceeded its size limit".into());
    }
    Ok(())
}
pub(super) fn check() -> Result<Vec<Release>, String> {
    // No startup call and no redirects to another host. Checking is user-driven.
    let temp = reserve(std::env::temp_dir().join(format!("mirror-catalog-{}.json", stamp())))?;
    fetch(CATALOG_URL, &temp.0, MAX_CATALOG, 30).map_err(
        |_| "Update information is currently unavailable. Nothing was installed or changed.",
    )?;
    parse(&fs::read(&temp.0).map_err(|e| e.to_string())?)
}
pub(super) fn download(release: &Release) -> Result<PathBuf, String> {
    if !safe_url(&release.url) {
        return Err("Unsupported release download URL".into());
    }
    let home = std::env::var_os("HOME").ok_or("No home directory for downloads")?;
    let dir = PathBuf::from(home).join("Downloads");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let temp = reserve(dir.join(format!(".mirror-download-{}.part", stamp())))?;
    fetch(&release.url, &temp.0, release.bytes, 900)?;
    if fs::metadata(&temp.0).map_err(|e| e.to_string())?.len() != release.bytes {
        return Err("Download size did not match the release catalog".into());
    }
    let hash = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .arg(&temp.0)
        .output()
        .map_err(|e| e.to_string())?;
    let digest = String::from_utf8_lossy(&hash.stdout)
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_owned();
    if !hash.status.success() || !digest.eq_ignore_ascii_case(&release.sha256) {
        return Err("Download checksum did not match. The incomplete file was removed.".into());
    }
    let name = release
        .url
        .rsplit('/')
        .next()
        .ok_or("Invalid download filename")?;
    let mut destination = dir.join(name);
    if destination.exists() {
        destination = dir.join(format!("{}-{name}", stamp()));
    }
    // Never replace an existing download. Link is atomic and fails if another
    // process creates the final name after our existence check.
    fs::hard_link(&temp.0, &destination).map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists => {
            "A file with that name already exists. Try the download again.".into()
        }
        _ => e.to_string(),
    })?;
    let _ = Command::new("/usr/bin/open")
        .arg("-R")
        .arg(&destination)
        .status();
    Ok(destination)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn download_origin_is_fixed() {
        assert!(safe_url(
            "https://mirror.prismals.net/releases/downloads/20261125/Mirror.zip"
        ));
        for url in [
            "http://mirror.prismals.net/releases/downloads/Mirror.zip",
            "https://mirror.prismals.net.evil.test/releases/downloads/Mirror.zip",
            "https://mirror.prismals.net/releases/downloads/../secret.zip",
            "https://mirror.prismals.net/releases/downloads/Mirror.zip?redirect=1",
        ] {
            assert!(!safe_url(url));
        }
    }
    #[test]
    fn invalid_hash_and_oversized_catalog_rejected() {
        assert!(parse(&vec![b' '; MAX_CATALOG as usize + 1]).is_err());
        assert!(parse(br#"{"schema_version":1,"downloads":[{"name":"Mirror","version":"0.1","platform":"macos-aarch64","url":"https://mirror.prismals.net/releases/downloads/one.zip","sha256":"bad","bytes":1}]}"#).is_err());
    }
}
