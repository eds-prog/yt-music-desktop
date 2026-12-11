//! Updates from the GitHub releases of this app: check the latest release, download its
//! installer, check the installer's SHA-256 against what GitHub reports, and run it silently.
//! Everything here runs on worker threads; results go back to the loop through `report`.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use windows::Win32::Networking::WinInet::DeleteUrlCacheEntryW;
use windows::Win32::System::Com::Urlmon::URLDownloadToFileW;
use windows::core::{HSTRING, IUnknown};

pub const REPO: &str = "eds-prog/yt-music-desktop";

#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    pub notes: String,
    url: String,
    sha256: String,
}

#[derive(Debug)]
pub enum Outcome {
    /// A newer version exists.
    Available(Release),
    UpToDate,
    /// The installer is downloaded and verified, ready to run.
    Ready(PathBuf),
    Failed(String),
}

fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let mut it = v.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u32>().ok());
    Some((it.next()??, it.next()??, it.next().flatten().unwrap_or(0)))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Downloads `url` into `to`, past the WinINet cache (a stale "latest release" would hide
/// an update). URLDownloadToFile follows GitHub's redirects and uses the system's proxy.
fn download(url: &str, to: &Path) -> Result<(), String> {
    let u = HSTRING::from(url);
    // not cached yet is the usual case: nothing to log
    let _ = unsafe { DeleteUrlCacheEntryW(&u) };
    unsafe { URLDownloadToFileW(None::<&IUnknown>, &u, &HSTRING::from(to.as_os_str()), 0, None) }
        .map_err(|e| format!("download of {url} failed: {e}"))
}

fn temp_dir() -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("ytm_webview-update");
    std::fs::create_dir_all(&dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    Ok(dir)
}

/// The latest release, if it's newer than this build.
pub fn check() -> Outcome {
    match latest() {
        Ok(r) if is_newer(&r.version, env!("CARGO_PKG_VERSION")) => Outcome::Available(r),
        Ok(r) => {
            log::info!("up to date ({} here, {} on GitHub)", env!("CARGO_PKG_VERSION"), r.version);
            Outcome::UpToDate
        }
        Err(e) => Outcome::Failed(e),
    }
}

fn latest() -> Result<Release, String> {
    let file = temp_dir()?.join("latest.json");
    download(&format!("https://api.github.com/repos/{REPO}/releases/latest"), &file)?;
    let text = std::fs::read_to_string(&file).map_err(|e| format!("reading {}: {e}", file.display()))?;
    if let Err(e) = std::fs::remove_file(&file) {
        log::debug!("leftover {}: {e}", file.display());
    }
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("release info isn't JSON: {e}"))?;
    let version = json["tag_name"].as_str().ok_or("release without a tag")?.trim_start_matches('v').to_string();
    let notes = json["body"].as_str().unwrap_or("").trim().to_string();
    let assets = json["assets"].as_array().ok_or("release without files")?;
    let setup = assets
        .iter()
        .find(|a| a["name"].as_str().is_some_and(|n| n.starts_with("YTMusic-Setup-") && n.ends_with(".exe")))
        .ok_or("release without an installer")?;
    let url = setup["browser_download_url"].as_str().ok_or("installer without a link")?.to_string();
    // only this repo's own release files, whatever the JSON says
    if !url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) {
        return Err(format!("installer link outside the repo's releases: {url}"));
    }
    // GitHub computes this itself on upload ("sha256:<hex>")
    let sha256 = setup["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .ok_or("release without the installer's SHA-256")?
        .to_ascii_lowercase();
    Ok(Release { version, notes, url, sha256 })
}

/// Downloads the installer and checks it; a file that doesn't match is deleted.
pub fn fetch(r: &Release) -> Outcome {
    let path = match temp_dir() {
        Ok(d) => d.join(format!("YTMusic-Setup-{}.exe", r.version)),
        Err(e) => return Outcome::Failed(e),
    };
    if let Err(e) = download(&r.url, &path) {
        return Outcome::Failed(e);
    }
    let got = match std::fs::read(&path) {
        Ok(bytes) => Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect::<String>(),
        Err(e) => return Outcome::Failed(format!("reading {}: {e}", path.display())),
    };
    if got != r.sha256 {
        if let Err(e) = std::fs::remove_file(&path) {
            log::warn!("couldn't delete the bad download {}: {e}", path.display());
        }
        return Outcome::Failed(format!("installer's SHA-256 is {got}, GitHub says {}", r.sha256));
    }
    log::info!("update {} downloaded and verified: {}", r.version, path.display());
    Outcome::Ready(path)
}

/// Runs the installer silently; it closes this app, installs, and starts the new version.
pub fn install(path: &Path) -> Result<(), String> {
    std::process::Command::new(path)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/UPDATE"])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("couldn't start {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn versions() {
        assert!(is_newer("0.3.0", "0.2.0"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
        assert!(!is_newer("garbage", "0.2.0"));
    }
}
