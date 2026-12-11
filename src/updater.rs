//! Standalone GitHub release checker & Android APK self-updater for OpenRig BT Midi.
//!
//! Looks for `OpenRig-BT-Midi-v<MAJOR.MINOR.PATCH>-android.<N>.apk` + its `.sha256` on
//! `askitcommv-bit/openrig-bt-midi`, verifies SHA-256, package name, versionCode and signing
//! certificate, and installs via Android's PackageInstaller. On desktop preview, "Updates"
//! opens the GitHub releases page in the browser.

use serde::Deserialize;
#[cfg(target_os = "android")]
use std::path::PathBuf;
#[cfg(target_os = "android")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(target_os = "android")]
use std::time::{Duration, Instant};

pub const REPO: &str = crate::UPDATE_REPO;
pub const APK_PREFIX: &str = "OpenRig-BT-Midi-v";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct AndroidVersion {
    pub version: (u32, u32, u32),
    pub build: u32,
}

impl AndroidVersion {
    pub fn from_version_code(code: i64) -> Option<Self> {
        if code <= 0 {
            return None;
        }
        Some(Self {
            version: (
                (code / 10_000_000) as u32,
                (code / 100_000 % 100) as u32,
                (code / 1_000 % 100) as u32,
            ),
            build: (code % 1_000) as u32,
        })
    }

    pub fn label(&self) -> String {
        let (maj, min, pat) = self.version;
        format!("v{maj}.{min}.{pat}-android.{}", self.build)
    }
}

pub fn parse_semver(tag: &str) -> Option<(u32, u32, u32)> {
    let s = tag.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let maj: u32 = parts.next()?.parse().ok()?;
    let min: u32 = parts.next()?.parse().ok()?;
    let pat: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((maj, min, pat))
}

pub fn apk_build(name: &str, version: (u32, u32, u32)) -> Option<u32> {
    let (maj, min, pat) = version;
    let expected = format!("{APK_PREFIX}{maj}.{min}.{pat}-android.").to_ascii_lowercase();
    let low = name.to_ascii_lowercase();
    let digits = low.strip_prefix(&expected)?.strip_suffix(".apk")?;
    if digits.is_empty() || digits.len() > 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

pub fn parse_sha256_file(text: &str) -> Option<String> {
    let token = text.split_whitespace().next()?;
    if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(token.to_ascii_lowercase())
    } else {
        None
    }
}

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: (u32, u32, u32),
    pub build: u32,
    pub notes: String,
    pub html_url: String,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub sha256_url: Option<String>,
}

impl ReleaseInfo {
    pub fn window_label(&self) -> String {
        AndroidVersion { version: self.version, build: self.build }.label()
    }

    pub fn status_label(&self, installed_ver: (u32, u32, u32)) -> String {
        if self.version == installed_ver {
            self.window_label()
        } else {
            self.tag.clone()
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum Status {
    Idle,
    Checking,
    UpToDate { note: Option<String> },
    Available(ReleaseInfo),
    Downloading { info: ReleaseInfo, received: u64, total: Option<u64> },
    NeedsPermission { info: ReleaseInfo, apk_path: String },
    Installing { info: ReleaseInfo, message: String },
    Error(String),
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[allow(dead_code)]
fn pick_release(rel: GhRelease, installed: AndroidVersion) -> Result<Status, String> {
    let version = parse_semver(&rel.tag_name)
        .ok_or_else(|| format!("Unrecognized release tag: {}", rel.tag_name))?;
    let best = rel
        .assets
        .iter()
        .filter_map(|a| apk_build(&a.name, version).map(|n| (a, n)))
        .max_by_key(|&(_, n)| n);
    let Some((apk, build)) = best else {
        let note = (version > installed.version).then(|| {
            let (maj, min, pat) = version;
            format!("v{maj}.{min}.{pat} has no Android APK attached yet.")
        });
        return Ok(Status::UpToDate { note });
    };
    if (AndroidVersion { version, build }) <= installed {
        return Ok(Status::UpToDate { note: None });
    }
    let want_sha = format!("{}.sha256", apk.name).to_ascii_lowercase();
    let sha256_url = rel
        .assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase() == want_sha)
        .map(|a| a.browser_download_url.clone());
    let html_url = if rel.html_url.is_empty() {
        format!("https://github.com/{REPO}/releases/tag/{}", rel.tag_name)
    } else {
        rel.html_url
    };
    Ok(Status::Available(ReleaseInfo {
        tag: rel.tag_name,
        version,
        build,
        notes: rel.body.unwrap_or_default().trim().to_string(),
        html_url,
        asset_name: apk.name.clone(),
        asset_url: apk.browser_download_url.clone(),
        asset_size: apk.size,
        sha256_url,
    }))
}

pub struct Updater {
    pub open: bool,
    status: Arc<Mutex<Status>>,
    #[cfg(target_os = "android")]
    cancel: Arc<AtomicBool>,
    #[cfg(target_os = "android")]
    last_check: Option<Instant>,
}

impl Default for Updater {
    fn default() -> Self {
        Self::new()
    }
}

impl Updater {
    pub fn new() -> Self {
        Self {
            open: false,
            status: Arc::new(Mutex::new(Status::Idle)),
            #[cfg(target_os = "android")]
            cancel: Arc::new(AtomicBool::new(false)),
            #[cfg(target_os = "android")]
            last_check: None,
        }
    }

    pub fn releases_url() -> String {
        format!("https://github.com/{REPO}/releases")
    }

    pub fn supported() -> bool {
        cfg!(target_os = "android")
    }

    pub fn status(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or(Status::Idle)
    }

    pub fn status_bar_label(&self) -> Option<String> {
        let cur = parse_semver(env!("CARGO_PKG_VERSION")).unwrap_or((0, 0, 0));
        match self.status() {
            Status::Available(info) => Some(format!("Update {}", info.status_label(cur))),
            Status::Downloading { .. } | Status::Installing { .. } => Some("Updating...".into()),
            Status::NeedsPermission { .. } => Some("Finish update".into()),
            _ => None,
        }
    }

    pub fn open_window(&mut self) {
        if !Self::supported() {
            crate::platform::open_url(&Self::releases_url());
            return;
        }
        self.open = true;
        if matches!(self.status(), Status::Idle) {
            self.start_check(false);
        }
    }

    pub fn start_check(&mut self, silent: bool) {
        #[cfg(not(target_os = "android"))]
        {
            let _ = silent;
        }
        #[cfg(target_os = "android")]
        {
            if matches!(self.status(), Status::Checking | Status::Downloading { .. } | Status::Installing { .. }) {
                return;
            }
            self.last_check = Some(Instant::now());
            if !silent {
                *self.status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Checking;
            }
            let status = Arc::clone(&self.status);
            let _ = std::thread::Builder::new().name("btmidi-update-check".into()).spawn(move || {
                let res = check_now();
                let mut guard = status.lock().unwrap_or_else(|e| e.into_inner());
                match res {
                    Ok(next) => *guard = next,
                    Err(e) => {
                        log::warn!("update check failed: {e}");
                        if !silent {
                            *guard = Status::Error(e);
                        }
                    }
                }
                crate::platform::wake::wake();
            });
        }
    }

    pub fn start_download_and_install(&mut self, info: ReleaseInfo) {
        #[cfg(not(target_os = "android"))]
        {
            crate::platform::open_url(&info.html_url);
        }
        #[cfg(target_os = "android")]
        {
            self.cancel.store(false, Ordering::Relaxed);
            let status = Arc::clone(&self.status);
            let cancel = Arc::clone(&self.cancel);
            *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Downloading {
                info: info.clone(),
                received: 0,
                total: (info.asset_size > 0).then_some(info.asset_size),
            };
            let _ = std::thread::Builder::new().name("btmidi-update-dl".into()).spawn(move || {
                download_and_install(info, status, cancel);
            });
        }
    }

    pub fn retry_install(&mut self, info: ReleaseInfo, apk_path: String) {
        #[cfg(not(target_os = "android"))]
        {
            let _ = (info, apk_path);
        }
        #[cfg(target_os = "android")]
        {
            let status = Arc::clone(&self.status);
            let _ = std::thread::Builder::new().name("btmidi-update-install".into()).spawn(move || {
                begin_install(info, PathBuf::from(apk_path), status);
            });
        }
    }

    pub fn cancel_download(&self) {
        #[cfg(target_os = "android")]
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn poll(&mut self) {
        #[cfg(target_os = "android")]
        {
            use crate::platform::android::installer;
            if installer::take_resumed() {
                if let Status::NeedsPermission { info, apk_path } = self.status() {
                    if matches!(installer::permission(), Ok(installer::Permission::Granted)) {
                        self.retry_install(info, apk_path);
                    }
                }
                if self.last_check.is_some_and(|t| t.elapsed() >= Duration::from_secs(24 * 3600)) {
                    self.start_check(true);
                }
            }
            while let Some(ev) = installer::take_event() {
                let mut guard = self.status.lock().unwrap_or_else(|e| e.into_inner());
                let info = match &*guard {
                    Status::Installing { info, .. } => Some(info.clone()),
                    _ => None,
                };
                match ev.status {
                    -1 => {
                        if let Some(info) = info {
                            *guard = Status::Installing {
                                info,
                                message: "Confirm the update prompt from Android...".into(),
                            };
                        }
                    }
                    0 => {
                        *guard = Status::UpToDate { note: Some("Update installed.".into()) };
                    }
                    3 => {
                        if let Some(info) = info {
                            *guard = Status::Available(info);
                        } else {
                            *guard = Status::Error("Install cancelled.".into());
                        }
                    }
                    code => {
                        let detail = ev.message.unwrap_or_else(|| format!("Android installer status {code}"));
                        *guard = Status::Error(format!("Install failed: {detail}"));
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "android")]
fn user_agent() -> String {
    format!("OpenRig-BT-Midi/{} (+https://askit.fun)", crate::version())
}

#[cfg(target_os = "android")]
fn installed_version() -> AndroidVersion {
    let ver = parse_semver(env!("CARGO_PKG_VERSION")).unwrap_or((0, 0, 0));
    let code = crate::platform::android::installer::installed().ok().map(|(c, _)| c);
    match code.and_then(AndroidVersion::from_version_code) {
        Some(v) if v.version == ver => v,
        _ => AndroidVersion { version: ver, build: 0 },
    }
}

#[cfg(target_os = "android")]
fn check_now() -> Result<Status, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let req = crate::platform::http::HttpRequest::new(url)
        .header("Accept", "application/vnd.github+json")
        .user_agent(user_agent());
    let resp = crate::platform::http::http_get(&req)?;
    if resp.status == 404 {
        return Ok(Status::UpToDate { note: Some("No releases published yet.".into()) });
    }
    if !(200..300).contains(&resp.status) {
        return Err(format!("GitHub returned HTTP {}", resp.status));
    }
    let rel: GhRelease = serde_json::from_slice(&resp.body).map_err(|e| format!("Invalid GitHub JSON: {e}"))?;
    pick_release(rel, installed_version())
}

#[cfg(target_os = "android")]
fn download_and_install(info: ReleaseInfo, status: Arc<Mutex<Status>>, cancel: Arc<AtomicBool>) {
    let fail = |msg: String| {
        *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Error(msg);
        crate::platform::wake::wake();
    };
    let Some(sha_url) = info.sha256_url.as_deref() else {
        fail("This release has no .sha256 file; refusing to install an unverified APK.".into());
        return;
    };
    let sha_req = crate::platform::http::HttpRequest::new(sha_url).user_agent(user_agent());
    let expected_sha = match crate::platform::http::http_get(&sha_req) {
        Ok(r) if (200..300).contains(&r.status) => match std::str::from_utf8(&r.body).ok().and_then(parse_sha256_file) {
            Some(h) => h,
            None => return fail("Invalid .sha256 checksum file on GitHub.".into()),
        },
        Ok(r) => return fail(format!("Couldn't fetch .sha256 (HTTP {}).", r.status)),
        Err(e) => return fail(format!("Couldn't fetch .sha256: {e}")),
    };

    let dir = crate::platform::android::dirs::cache()
        .map(|p| p.join("updates"))
        .unwrap_or_else(|| std::env::temp_dir().join("updates"));
    let apk_path = dir.join(&info.asset_name);
    let dl_req = crate::platform::http::HttpRequest::new(&info.asset_url).user_agent(user_agent());
    let status_cb = Arc::clone(&status);
    let info_cb = info.clone();
    let dl = crate::platform::http::download_to_file(&dl_req, &apk_path, &cancel, |p| {
        *status_cb.lock().unwrap_or_else(|e| e.into_inner()) = Status::Downloading {
            info: info_cb.clone(),
            received: p.received,
            total: p.total.or((info_cb.asset_size > 0).then_some(info_cb.asset_size)),
        };
        crate::platform::wake::wake();
    });
    match dl {
        Ok(r) if (200..300).contains(&r.status) => {}
        Ok(r) => return fail(format!("Download failed (HTTP {}).", r.status)),
        Err(e) if e == crate::platform::http::CANCELLED => {
            *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Available(info);
            crate::platform::wake::wake();
            return;
        }
        Err(e) => return fail(format!("Download failed: {e}")),
    }

    let meta = match crate::platform::android::installer::inspect(&apk_path) {
        Ok(m) => m,
        Err(e) => return fail(format!("Downloaded APK couldn't be verified: {e}")),
    };
    if meta.sha256.to_ascii_lowercase() != expected_sha {
        let _ = std::fs::remove_file(&apk_path);
        return fail("SHA-256 mismatch on downloaded APK.".into());
    }
    if !meta.same_package {
        let _ = std::fs::remove_file(&apk_path);
        return fail(format!("APK package '{}' does not match this app.", meta.package));
    }
    if meta.signer == crate::platform::android::installer::Signer::Different {
        return fail("This update was signed with a different key. Export your layouts, uninstall this build, and install the release APK manually.".into());
    }

    begin_install(info, apk_path, status);
}

#[cfg(target_os = "android")]
fn begin_install(info: ReleaseInfo, apk_path: PathBuf, status: Arc<Mutex<Status>>) {
    use crate::platform::android::installer;
    match installer::permission() {
        Ok(installer::Permission::Granted) => {
            *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Installing {
                info: info.clone(),
                message: "Preparing Android installer...".into(),
            };
            crate::platform::wake::wake();
            if let Err(e) = installer::install(&apk_path) {
                *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Error(format!("Couldn't start install: {e}"));
                crate::platform::wake::wake();
            }
        }
        Ok(installer::Permission::NotGranted) => {
            *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::NeedsPermission {
                info,
                apk_path: apk_path.to_string_lossy().into_owned(),
            };
            crate::platform::wake::wake();
        }
        Ok(installer::Permission::NotDeclared) => {
            *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Error("This APK lacks REQUEST_INSTALL_PACKAGES.".into());
            crate::platform::wake::wake();
        }
        Err(e) => {
            *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Error(e);
            crate::platform::wake::wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_apk_build_and_semver() {
        assert_eq!(parse_semver("v0.1.0"), Some((0, 1, 0)));
        assert_eq!(parse_semver("0.2.3-android.4"), Some((0, 2, 3)));
        assert_eq!(apk_build("OpenRig-BT-Midi-v0.1.0-android.11.apk", (0, 1, 0)), Some(11));
        assert_eq!(apk_build("OpenRig-BT-Midi-v0.2.0-android.1.apk", (0, 1, 0)), None);
        assert_eq!(
            parse_sha256_file("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  file.apk"),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into())
        );
    }

    #[test]
    fn picks_newest_android_build() {
        let rel = GhRelease {
            tag_name: "v0.1.0".into(),
            body: Some("Notes".into()),
            html_url: "https://github.com/askitcommv-bit/openrig-bt-midi/releases/tag/v0.1.0".into(),
            assets: vec![
                GhAsset { name: "OpenRig-BT-Midi-v0.1.0-android.9.apk".into(), browser_download_url: "u9".into(), size: 10 },
                GhAsset { name: "OpenRig-BT-Midi-v0.1.0-android.12.apk".into(), browser_download_url: "u12".into(), size: 12 },
                GhAsset { name: "OpenRig-BT-Midi-v0.1.0-android.12.apk.sha256".into(), browser_download_url: "s12".into(), size: 64 },
            ],
        };
        let installed = AndroidVersion { version: (0, 1, 0), build: 11 };
        match pick_release(rel, installed).unwrap() {
            Status::Available(info) => {
                assert_eq!(info.build, 12);
                assert_eq!(info.sha256_url.as_deref(), Some("s12"));
            }
            other => panic!("expected Available, got {other:?}"),
        }
    }
}
