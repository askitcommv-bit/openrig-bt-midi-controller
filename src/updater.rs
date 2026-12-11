//! Standalone GitHub release checker & Android APK self-updater for OpenRig BT MIDI Controller.
//!
//! Mirrors OpenRig's Android updater flow:
//! 1. Checks `askitcommv-bit/openrig-bt-midi-controller`'s `/releases/latest` at start and every
//!    24 hours when returning to the foreground.
//! 2. Picks `OpenRig-BT-MIDI-Controller-v<MAJOR.MINOR.PATCH>.apk` (or legacy `-android.<N>.apk`)
//!    with a matching `.sha256` sidecar.
//! 3. Downloads to `<cache>/updates/`, verifies SHA-256, package ID, higher `versionCode`, and
//!    matching signing certificate, and caches `verified.json` so restarts (e.g. Android 11 after
//!    granting "Install unknown apps") resume directly at "Ready to install".
//! 4. Streams into Android's `PackageInstaller` session (silent on Android 12+ once self-installed).

use serde::{Deserialize, Serialize};
#[cfg(target_os = "android")]
use std::path::{Path, PathBuf};
#[cfg(target_os = "android")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(target_os = "android")]
use std::time::{Duration, Instant};

pub const REPO: &str = crate::UPDATE_REPO;
pub const APK_PREFIX: &str = "OpenRig-BT-MIDI-Controller-v";

#[cfg(target_os = "android")]
const RECORD_FILE: &str = "verified.json";
#[cfg(target_os = "android")]
const AWAITING_FILE: &str = "awaiting-permission";
#[cfg(target_os = "android")]
const RECHECK_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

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

    pub fn version_code(&self) -> i64 {
        let (maj, min, pat) = self.version;
        i64::from(maj) * 10_000_000
            + i64::from(min) * 100_000
            + i64::from(pat) * 1_000
            + i64::from(self.build)
    }

    pub fn label(&self) -> String {
        let (maj, min, pat) = self.version;
        if self.build == 0 {
            format!("v{maj}.{min}.{pat}")
        } else {
            format!("v{maj}.{min}.{pat}-android.{}", self.build)
        }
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
    let low = name.to_ascii_lowercase();
    let plain = format!("{APK_PREFIX}{maj}.{min}.{pat}.apk").to_ascii_lowercase();
    if low == plain {
        return Some(0);
    }
    let legacy = format!("{APK_PREFIX}{maj}.{min}.{pat}-android.").to_ascii_lowercase();
    let digits = low.strip_prefix(&legacy)?.strip_suffix(".apk")?;
    if digits.is_empty() || digits.len() > 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

pub fn parse_sha256_file(text: &str, asset_name: &str) -> Option<String> {
    let want = asset_name.to_ascii_lowercase();
    let mut fallback = None;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(token) = parts.next() else { continue };
        if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
            let hash = token.to_ascii_lowercase();
            let file = parts.next().map(|f| f.trim_start_matches('*').to_ascii_lowercase());
            if file.as_deref() == Some(want.as_str()) {
                return Some(hash);
            }
            if fallback.is_none() {
                fallback = Some(hash);
            }
        }
    }
    fallback
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
struct CachedApk {
    info: ReleaseInfo,
    sha256: String,
    version_code: i64,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum Status {
    Idle,
    Checking,
    UpToDate { note: Option<String> },
    Available(ReleaseInfo),
    Downloading { info: ReleaseInfo, received: u64, total: Option<u64>, phase: String },
    ReadyToInstall { info: ReleaseInfo, apk_path: String, note: Option<String> },
    Installing { info: ReleaseInfo, apk_path: String, message: String },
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

#[cfg(target_os = "android")]
struct SharedFlags {
    cancel: AtomicBool,
    needs_permission: AtomicBool,
    install_when_allowed: AtomicBool,
    started: AtomicBool,
    auto_open: AtomicBool,
    notice: Mutex<Option<String>>,
}

#[cfg(target_os = "android")]
impl Default for SharedFlags {
    fn default() -> Self {
        Self {
            cancel: AtomicBool::new(false),
            needs_permission: AtomicBool::new(false),
            install_when_allowed: AtomicBool::new(false),
            started: AtomicBool::new(false),
            auto_open: AtomicBool::new(false),
            notice: Mutex::new(None),
        }
    }
}

pub struct Updater {
    pub open: bool,
    status: Arc<Mutex<Status>>,
    #[cfg(target_os = "android")]
    flags: Arc<SharedFlags>,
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
            flags: Arc::new(SharedFlags::default()),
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

    pub fn needs_permission(&self) -> bool {
        #[cfg(target_os = "android")]
        {
            self.flags.needs_permission.load(Ordering::Relaxed)
        }
        #[cfg(not(target_os = "android"))]
        {
            false
        }
    }

    pub fn status_bar_label(&self) -> Option<String> {
        let cur = parse_semver(env!("CARGO_PKG_VERSION")).unwrap_or((0, 0, 0));
        match self.status() {
            Status::Available(info) => Some(format!("Update {}", info.status_label(cur))),
            Status::Downloading { .. } | Status::Installing { .. } => Some("Updating...".into()),
            Status::ReadyToInstall { .. } => Some("Install update".into()),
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
            if matches!(
                self.status(),
                Status::Checking | Status::Downloading { .. } | Status::Installing { .. }
            ) {
                return;
            }
            self.last_check = Some(Instant::now());
            if !silent {
                *self.status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Checking;
            }
            let status = Arc::clone(&self.status);
            let flags = Arc::clone(&self.flags);
            let _ = std::thread::Builder::new().name("btmidi-update-check".into()).spawn(move || {
                run_check(silent, status, flags);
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
            self.flags.cancel.store(false, Ordering::SeqCst);
            self.flags.install_when_allowed.store(true, Ordering::SeqCst);
            let status = Arc::clone(&self.status);
            let flags = Arc::clone(&self.flags);
            *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Downloading {
                info: info.clone(),
                received: 0,
                total: (info.asset_size > 0).then_some(info.asset_size),
                phase: "Downloading update...".into(),
            };
            let _ = std::thread::Builder::new().name("btmidi-update-dl".into()).spawn(move || {
                download_and_install(info, status, flags);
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
            self.flags.cancel.store(false, Ordering::SeqCst);
            self.flags.install_when_allowed.store(true, Ordering::SeqCst);
            let status = Arc::clone(&self.status);
            let flags = Arc::clone(&self.flags);
            let _ = std::thread::Builder::new().name("btmidi-update-install".into()).spawn(move || {
                begin_install(info, PathBuf::from(apk_path), status, flags);
            });
        }
    }

    pub fn cancel_download(&self) {
        #[cfg(target_os = "android")]
        {
            self.flags.cancel.store(true, Ordering::SeqCst);
            self.flags.install_when_allowed.store(false, Ordering::SeqCst);
            let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner());
            if let Status::ReadyToInstall { info, .. } = &*st {
                *st = Status::Available(info.clone());
                let _ = std::thread::Builder::new()
                    .name("btmidi-update-clear".into())
                    .spawn(clear_cache);
            }
        }
    }

    /// Drains Android installer events and resume notifications. Returns an optional startup/update
    /// toast notice (e.g. `"Updated to v0.1.1"`).
    pub fn poll(&mut self) -> Option<String> {
        #[cfg(not(target_os = "android"))]
        {
            None
        }
        #[cfg(target_os = "android")]
        {
            use crate::platform::android::installer;
            if self.flags.auto_open.swap(false, Ordering::AcqRel) {
                self.open = true;
            }
            let notice = self.flags.notice.lock().unwrap_or_else(|e| e.into_inner()).take();

            if installer::take_resumed() {
                let st = self.status();
                let stale = self.last_check.is_some_and(|t| t.elapsed() >= RECHECK_AFTER);
                if stale && is_quiet(&st) {
                    self.start_check(true);
                } else if let Status::ReadyToInstall { info, apk_path, .. } = st {
                    let status = Arc::clone(&self.status);
                    let flags = Arc::clone(&self.flags);
                    let _ = std::thread::Builder::new().name("btmidi-update-resume".into()).spawn(move || {
                        let perm = refresh_permission(&flags);
                        if perm == installer::Permission::Granted
                            && flags.install_when_allowed.load(Ordering::SeqCst)
                        {
                            begin_install(info, PathBuf::from(apk_path), status, flags);
                        }
                    });
                } else if matches!(st, Status::Downloading { .. }) {
                    let flags = Arc::clone(&self.flags);
                    let _ = std::thread::Builder::new().name("btmidi-update-perm".into()).spawn(move || {
                        let _ = refresh_permission(&flags);
                    });
                }
            }

            while let Some(ev) = installer::take_event() {
                let mut guard = self.status.lock().unwrap_or_else(|e| e.into_inner());
                let installing = match &*guard {
                    Status::Installing { info, apk_path, .. } => Some((info.clone(), apk_path.clone())),
                    _ => None,
                };
                match ev.status {
                    -1 => {
                        if let Some((info, apk_path)) = installing {
                            *guard = Status::Installing {
                                info,
                                apk_path,
                                message: "Confirm the update in Android's dialog.".into(),
                            };
                        }
                    }
                    0 => {
                        if let Some((info, apk_path)) = installing {
                            *guard = Status::Installing {
                                info,
                                apk_path,
                                message: "Installed. Android is restarting the app...".into(),
                            };
                        } else {
                            *guard = Status::UpToDate { note: Some("Update installed.".into()) };
                        }
                    }
                    3 => {
                        self.flags.install_when_allowed.store(false, Ordering::SeqCst);
                        if let Some((info, apk_path)) = installing {
                            *guard = Status::ReadyToInstall {
                                info,
                                apk_path,
                                note: Some("Installation cancelled. Tap Install to try again.".into()),
                            };
                            self.open = true;
                        } else {
                            *guard = Status::Error("Install cancelled.".into());
                        }
                    }
                    code => {
                        self.flags.install_when_allowed.store(false, Ordering::SeqCst);
                        let detail = ev.message.unwrap_or_else(|| format!("Android installer status {code}"));
                        *guard = Status::Error(format!("Install failed: {detail}"));
                        self.open = true;
                    }
                }
            }

            notice
        }
    }
}

#[cfg(target_os = "android")]
fn is_quiet(status: &Status) -> bool {
    matches!(
        status,
        Status::Idle | Status::Checking | Status::UpToDate { .. } | Status::Error(_) | Status::Available(_)
    )
}

#[cfg(target_os = "android")]
fn user_agent() -> String {
    format!("OpenRig-BT-MIDI-Controller/{} (+https://askit.fun)", crate::version())
}

#[cfg(target_os = "android")]
fn updates_dir() -> PathBuf {
    crate::platform::android::dirs::cache()
        .map(|p| p.join("updates"))
        .unwrap_or_else(|| std::env::temp_dir().join("updates"))
}

#[cfg(target_os = "android")]
fn apk_file(dir: &Path, name: &str) -> PathBuf {
    let safe: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    dir.join(safe.trim_start_matches('.'))
}

#[cfg(target_os = "android")]
fn read_record(dir: &Path) -> Option<CachedApk> {
    let bytes = std::fs::read(dir.join(RECORD_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[cfg(target_os = "android")]
fn clear_cache() {
    let dir = updates_dir();
    if dir.exists() {
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(target_os = "android")]
fn refresh_permission(flags: &SharedFlags) -> crate::platform::android::installer::Permission {
    use crate::platform::android::installer;
    let p = installer::permission().unwrap_or(installer::Permission::NotGranted);
    let needs = matches!(p, installer::Permission::NotGranted | installer::Permission::NotDeclared);
    if flags.needs_permission.swap(needs, Ordering::SeqCst) != needs {
        crate::platform::wake::wake();
    }
    p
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
fn startup_cache(installed: AndroidVersion, flags: &SharedFlags) -> (Option<CachedApk>, bool) {
    let dir = updates_dir();
    match read_record(&dir) {
        Some(r) if r.version_code <= installed.version_code() => {
            *flags.notice.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(format!("Updated to {}", r.info.window_label()));
            clear_cache();
            (None, false)
        }
        Some(r) if apk_file(&dir, &r.info.asset_name).is_file() => {
            let awaiting = dir.join(AWAITING_FILE).exists();
            (Some(r), awaiting)
        }
        _ => {
            clear_cache();
            (None, false)
        }
    }
}

#[cfg(target_os = "android")]
fn run_check(silent: bool, status: Arc<Mutex<Status>>, flags: Arc<SharedFlags>) {
    let installed = installed_version();
    let (cached, awaiting) = if flags.started.swap(true, Ordering::SeqCst) {
        (None, false)
    } else {
        startup_cache(installed, &flags)
    };
    let dir = updates_dir();

    let outcome = check_github(installed);
    let next = match outcome {
        Ok(Status::Available(info)) => match cached {
            Some(c) if c.info.asset_name == info.asset_name => {
                let apk_path = apk_file(&dir, &info.asset_name).to_string_lossy().into_owned();
                Status::ReadyToInstall { info, apk_path, note: None }
            }
            stale => {
                if stale.is_some() {
                    clear_cache();
                }
                Status::Available(info)
            }
        },
        Ok(other) => {
            if cached.is_some() {
                clear_cache();
            }
            other
        }
        Err(_) if cached.is_some() => {
            let c = cached.expect("checked");
            let apk_path = apk_file(&dir, &c.info.asset_name).to_string_lossy().into_owned();
            Status::ReadyToInstall { info: c.info, apk_path, note: None }
        }
        Err(e) => {
            log::warn!("update check failed: {e}");
            if silent {
                Status::Idle
            } else {
                Status::Error(e)
            }
        }
    };

    let waiting = matches!(next, Status::ReadyToInstall { .. });
    {
        let mut guard = status.lock().unwrap_or_else(|e| e.into_inner());
        if is_quiet(&guard) {
            *guard = next;
        }
    }
    if waiting && awaiting {
        flags.install_when_allowed.store(true, Ordering::SeqCst);
        flags.auto_open.store(true, Ordering::Release);
    }
    crate::platform::wake::wake();
}

#[cfg(target_os = "android")]
fn check_github(installed: AndroidVersion) -> Result<Status, String> {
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
    pick_release(rel, installed)
}

#[cfg(target_os = "android")]
fn download_and_install(info: ReleaseInfo, status: Arc<Mutex<Status>>, flags: Arc<SharedFlags>) {
    use crate::platform::android::installer;
    let fail = |msg: String| {
        flags.install_when_allowed.store(false, Ordering::SeqCst);
        *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Error(msg);
        flags.auto_open.store(true, Ordering::Release);
        crate::platform::wake::wake();
    };
    let set_phase = |phase: &str| {
        let mut guard = status.lock().unwrap_or_else(|e| e.into_inner());
        let (received, total) = match &*guard {
            Status::Downloading { received, total, .. } => (*received, *total),
            _ => (info.asset_size, (info.asset_size > 0).then_some(info.asset_size)),
        };
        *guard = Status::Downloading {
            info: info.clone(),
            received,
            total,
            phase: phase.into(),
        };
        drop(guard);
        crate::platform::wake::wake();
    };

    let Some(sha_url) = info.sha256_url.as_deref() else {
        return fail("This release has no .sha256 checksum file; refusing to install an unverified APK.".into());
    };
    if refresh_permission(&flags) == installer::Permission::NotDeclared {
        return fail("This build lacks REQUEST_INSTALL_PACKAGES and cannot self-update.".into());
    }

    let dir = updates_dir();
    let apk_path = apk_file(&dir, &info.asset_name);
    let record = read_record(&dir).filter(|r| r.info.asset_name == info.asset_name && apk_path.is_file());

    let expected_sha = match &record {
        Some(r) => {
            set_phase("Checking downloaded update...");
            r.sha256.clone()
        }
        None => {
            let _ = std::fs::remove_file(dir.join(RECORD_FILE));
            let dl_req = crate::platform::http::HttpRequest::new(&info.asset_url).user_agent(user_agent());
            let status_cb = Arc::clone(&status);
            let info_cb = info.clone();
            let dl = crate::platform::http::download_to_file(&dl_req, &apk_path, &flags.cancel, |p| {
                *status_cb.lock().unwrap_or_else(|e| e.into_inner()) = Status::Downloading {
                    info: info_cb.clone(),
                    received: p.received,
                    total: p.total.or((info_cb.asset_size > 0).then_some(info_cb.asset_size)),
                    phase: "Downloading update...".into(),
                };
                crate::platform::wake::wake();
            });
            match dl {
                Ok(r) if (200..300).contains(&r.status) => {}
                Ok(r) => {
                    let _ = std::fs::remove_file(&apk_path);
                    return fail(format!("Download failed (HTTP {}).", r.status));
                }
                Err(e) if e == crate::platform::http::CANCELLED || flags.cancel.load(Ordering::SeqCst) => {
                    let _ = std::fs::remove_file(&apk_path);
                    flags.install_when_allowed.store(false, Ordering::SeqCst);
                    *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Available(info);
                    crate::platform::wake::wake();
                    return;
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&apk_path);
                    return fail(format!("Download failed: {e}"));
                }
            }

            set_phase("Verifying SHA-256 checksum...");
            let sha_req = crate::platform::http::HttpRequest::new(sha_url).user_agent(user_agent());
            match crate::platform::http::http_get(&sha_req) {
                Ok(r) if (200..300).contains(&r.status) => {
                    match std::str::from_utf8(&r.body)
                        .ok()
                        .and_then(|s| parse_sha256_file(s, &info.asset_name))
                    {
                        Some(h) => h,
                        None => {
                            clear_cache();
                            return fail("Invalid .sha256 checksum file on GitHub.".into());
                        }
                    }
                }
                Ok(r) => return fail(format!("Couldn't fetch .sha256 (HTTP {}).", r.status)),
                Err(e) => return fail(format!("Couldn't fetch .sha256: {e}")),
            }
        }
    };

    let meta = match installer::inspect(&apk_path) {
        Ok(m) => m,
        Err(e) => {
            clear_cache();
            return fail(format!("Downloaded APK couldn't be verified: {e}"));
        }
    };
    if !meta.sha256.eq_ignore_ascii_case(&expected_sha) {
        clear_cache();
        return fail("SHA-256 mismatch on downloaded APK. Nothing was installed; try again.".into());
    }
    if !meta.same_package {
        clear_cache();
        return fail(format!("APK package '{}' does not match this app.", meta.package));
    }
    let installed = installed_version();
    if meta.version_code <= installed.version_code() {
        clear_cache();
        return fail(format!(
            "Downloaded APK (build {}) is not newer than the installed build ({}).",
            AndroidVersion::from_version_code(meta.version_code)
                .map_or_else(|| meta.version_code.to_string(), |v| v.label()),
            installed.label()
        ));
    }
    if meta.signer == installer::Signer::Different {
        clear_cache();
        return fail(
            "This update was signed with a different key. Back up your layouts (Settings > Back up all layouts), uninstall this build, and install the release APK manually."
                .into(),
        );
    }

    if record.is_none() {
        let cached = CachedApk {
            info: info.clone(),
            sha256: meta.sha256.to_ascii_lowercase(),
            version_code: meta.version_code,
        };
        if let Ok(json) = serde_json::to_vec_pretty(&cached) {
            let _ = crate::store::write_atomic(&dir.join(RECORD_FILE), &json);
        }
    }

    if flags.cancel.load(Ordering::SeqCst) {
        flags.install_when_allowed.store(false, Ordering::SeqCst);
        *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Available(info);
        crate::platform::wake::wake();
        return;
    }

    begin_install(info, apk_path, status, flags);
}

#[cfg(target_os = "android")]
fn begin_install(info: ReleaseInfo, apk_path: PathBuf, status: Arc<Mutex<Status>>, flags: Arc<SharedFlags>) {
    use crate::platform::android::installer;
    let dir = updates_dir();
    match refresh_permission(&flags) {
        installer::Permission::Granted => {
            let _ = std::fs::remove_file(dir.join(AWAITING_FILE));
            let apk_str = apk_path.to_string_lossy().into_owned();
            *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Installing {
                info: info.clone(),
                apk_path: apk_str,
                message: "Installing... Android may ask you to confirm.".into(),
            };
            crate::platform::wake::wake();
            if let Err(e) = installer::install(&apk_path) {
                flags.install_when_allowed.store(false, Ordering::SeqCst);
                *status.lock().unwrap_or_else(|e| e.into_inner()) =
                    Status::Error(format!("Couldn't start install: {e}"));
                flags.auto_open.store(true, Ordering::Release);
                crate::platform::wake::wake();
            }
        }
        installer::Permission::NotGranted => {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join(AWAITING_FILE), b"");
            *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::ReadyToInstall {
                info,
                apk_path: apk_path.to_string_lossy().into_owned(),
                note: None,
            };
            crate::platform::wake::wake();
        }
        installer::Permission::NotDeclared => {
            flags.install_when_allowed.store(false, Ordering::SeqCst);
            *status.lock().unwrap_or_else(|e| e.into_inner()) =
                Status::Error("This APK lacks REQUEST_INSTALL_PACKAGES.".into());
            crate::platform::wake::wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_apk_build_and_semver() {
        assert_eq!(parse_semver("v0.1.1"), Some((0, 1, 1)));
        assert_eq!(parse_semver("0.2.3-android.4"), Some((0, 2, 3)));
        assert_eq!(apk_build("OpenRig-BT-MIDI-Controller-v0.1.1.apk", (0, 1, 1)), Some(0));
        assert_eq!(apk_build("OpenRig-BT-MIDI-Controller-v0.1.0-android.11.apk", (0, 1, 0)), Some(11));
        assert_eq!(apk_build("OpenRig-BT-MIDI-Controller-v0.2.0.apk", (0, 1, 0)), None);
        let plain = AndroidVersion { version: (0, 1, 1), build: 0 };
        assert_eq!(plain.label(), "v0.1.1");
        assert_eq!(AndroidVersion::from_version_code(plain.version_code()), Some(plain));
        let legacy = AndroidVersion { version: (1, 2, 3), build: 45 };
        assert_eq!(legacy.label(), "v1.2.3-android.45");
        assert_eq!(AndroidVersion::from_version_code(legacy.version_code()), Some(legacy));
        assert_eq!(
            parse_sha256_file(
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  OpenRig-BT-MIDI-Controller-v0.1.1.apk",
                "OpenRig-BT-MIDI-Controller-v0.1.1.apk"
            ),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into())
        );
    }

    #[test]
    fn picks_clean_apk_and_upgrades_from_legacy_build() {
        let rel = GhRelease {
            tag_name: "v0.1.1".into(),
            body: Some("Notes".into()),
            html_url: "https://github.com/askitcommv-bit/openrig-bt-midi-controller/releases/tag/v0.1.1".into(),
            assets: vec![
                GhAsset { name: "OpenRig-BT-MIDI-Controller-v0.1.1.apk".into(), browser_download_url: "u1".into(), size: 12 },
                GhAsset { name: "OpenRig-BT-MIDI-Controller-v0.1.1.apk.sha256".into(), browser_download_url: "s1".into(), size: 64 },
            ],
        };
        let installed = AndroidVersion { version: (0, 1, 0), build: 10 };
        match pick_release(rel, installed).unwrap() {
            Status::Available(info) => {
                assert_eq!(info.version, (0, 1, 1));
                assert_eq!(info.build, 0);
                assert_eq!(info.window_label(), "v0.1.1");
                assert_eq!(info.sha256_url.as_deref(), Some("s1"));
            }
            other => panic!("expected Available, got {other:?}"),
        }
    }
}
