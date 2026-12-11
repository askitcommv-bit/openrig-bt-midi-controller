//! Support & shout-outs wall state for OpenRig BT MIDI Controller (`btmidi` on askit.fun).
//!
//! - Zero network activity at startup: loads local `support_state.json` and cached
//!   `supporters.json` from the app data folder.
//! - Fetches `https://askit.fun/api/btmidi-shoutouts.php` on a background thread only when the
//!   user opens the Support & About modal, updating the cache atomically on success.

use crate::store;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SUPPORT_URL: &str = "https://askit.fun/btmidi/support/";
pub const SUPPORT_HOST: &str = "askit.fun/btmidi/support";
pub const SHOUTOUTS_API_URL: &str = "https://askit.fun/api/btmidi-shoutouts.php";

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct SupportStateFile {
    prompt_seen: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Wall {
    pub total: u32,
    pub shoutouts: Vec<Shoutout>,
    /// When this list came from askit.fun (ms since the UNIX epoch).
    pub fetched_at: u64,
}

/// One supporter shout-out (accepts both API snake_case and cached camelCase).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Shoutout {
    pub name: String,
    pub message: String,
    /// `"single"` or `"recurring"`.
    pub frequency: String,
    #[serde(alias = "frequency_label")]
    pub frequency_label: String,
    pub amount: Option<f64>,
    pub currency: String,
    pub date: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ApiResponse {
    success: bool,
    total: Option<u32>,
    shoutouts: Vec<Shoutout>,
}

#[derive(Clone, Debug, Default)]
pub struct WallSnapshot {
    pub wall: Option<Wall>,
    pub loading: bool,
    pub live: bool,
}

pub struct Support {
    pub open: bool,
    state_path: PathBuf,
    cache_path: PathBuf,
    prompt_seen: bool,
    shared: Arc<Mutex<WallSnapshot>>,
    busy: Arc<AtomicBool>,
}

impl Support {
    /// Loads local support state and cached shout-outs from `data_dir`. Never touches the network.
    pub fn open(data_dir: &Path) -> Self {
        Self::with_paths(data_dir.join("support_state.json"), data_dir.join("supporters.json"))
    }

    pub fn with_paths(state_path: PathBuf, cache_path: PathBuf) -> Self {
        let prompt_seen = std::fs::read_to_string(&state_path)
            .ok()
            .and_then(|t| serde_json::from_str::<SupportStateFile>(&t).ok())
            .map(|s| s.prompt_seen)
            .unwrap_or(false);
        let cached = std::fs::read_to_string(&cache_path)
            .ok()
            .and_then(|t| serde_json::from_str::<Wall>(&t).ok());
        Self {
            open: false,
            state_path,
            cache_path,
            prompt_seen,
            shared: Arc::new(Mutex::new(WallSnapshot {
                wall: cached,
                loading: false,
                live: false,
            })),
            busy: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn prompt_seen(&self) -> bool {
        self.prompt_seen
    }

    pub fn dismiss_prompt(&mut self) {
        if self.prompt_seen {
            return;
        }
        self.prompt_seen = true;
        let state = SupportStateFile { prompt_seen: true };
        if let Ok(json) = serde_json::to_string_pretty(&state) {
            let _ = store::write_atomic(&self.state_path, json.as_bytes());
        }
    }

    /// Opens the Support & About modal (dismissing the one-time card) and refreshes shout-outs.
    pub fn open_modal(&mut self) {
        self.dismiss_prompt();
        self.open = true;
        self.start_refresh();
    }

    pub fn close_modal(&mut self) {
        self.open = false;
    }

    pub fn wall_snapshot(&self) -> WallSnapshot {
        self.shared.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn open_support_page(&self) {
        crate::platform::open_url(SUPPORT_URL);
    }

    fn start_refresh(&self) {
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Ok(mut st) = self.shared.lock() {
            st.loading = true;
        }
        crate::platform::wake::wake();

        let shared = Arc::clone(&self.shared);
        let busy = Arc::clone(&self.busy);
        let cache_path = self.cache_path.clone();

        let _ = std::thread::Builder::new().name("btmidi-shoutouts".into()).spawn(move || {
            match fetch_wall(SHOUTOUTS_API_URL) {
                Ok(wall) => {
                    if let Ok(json) = serde_json::to_string_pretty(&wall) {
                        let _ = store::write_atomic(&cache_path, json.as_bytes());
                    }
                    if let Ok(mut st) = shared.lock() {
                        st.wall = Some(wall);
                        st.live = true;
                        st.loading = false;
                    }
                }
                Err(e) => {
                    log::debug!("shout-outs fetch skipped/failed: {e}");
                    if let Ok(mut st) = shared.lock() {
                        st.live = false;
                        st.loading = false;
                    }
                }
            }
            busy.store(false, Ordering::SeqCst);
            crate::platform::wake::wake();
        });
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn parse_shoutouts(body: &[u8], now: u64) -> Result<Wall, String> {
    let r: ApiResponse = serde_json::from_slice(body).map_err(|e| format!("unexpected answer: {e}"))?;
    if !r.success {
        return Err("the shout-outs API reported an error".into());
    }
    let shoutouts: Vec<Shoutout> = r
        .shoutouts
        .into_iter()
        .filter(|s| !s.name.trim().is_empty())
        .collect();
    let total = r.total.unwrap_or(shoutouts.len() as u32);
    Ok(Wall { total, shoutouts, fetched_at: now })
}

pub fn is_recurring(s: &Shoutout) -> bool {
    s.frequency.trim().eq_ignore_ascii_case("recurring")
}

pub fn frequency_badge(s: &Shoutout) -> &str {
    let label = s.frequency_label.trim();
    if !label.is_empty() {
        label
    } else if is_recurring(s) {
        "Monthly Backer"
    } else {
        "Supporter"
    }
}

pub fn format_money(amount: Option<f64>, currency: &str) -> String {
    let Some(a) = amount else { return String::new() };
    if !a.is_finite() || a < 0.0 {
        return String::new();
    }
    let code = currency.trim();
    if code.is_empty() {
        return String::new();
    }
    let num = if (a - a.round()).abs() < 1e-6 {
        format!("{}", a.round() as u64)
    } else {
        format!("{a:.2}")
    };
    match code.to_ascii_uppercase().as_str() {
        "EUR" => format!("€{num}"),
        "USD" => format!("${num}"),
        "GBP" => format!("£{num}"),
        "JPY" => format!("¥{num}"),
        "CAD" => format!("CA${num}"),
        "AUD" => format!("A${num}"),
        other => format!("{other} {num}"),
    }
}

pub fn format_meta(s: &Shoutout) -> String {
    let paid = format_money(s.amount, &s.currency);
    let date = s.date.trim();
    match (paid.is_empty(), date.is_empty()) {
        (true, true) => String::new(),
        (false, true) => paid,
        (true, false) => date.to_string(),
        (false, false) => format!("{paid} · {date}"),
    }
}

pub fn format_age(fetched_at_ms: u64, now_ms: u64) -> String {
    if fetched_at_ms == 0 || now_ms <= fetched_at_ms {
        return "just now".to_string();
    }
    let secs = (now_ms - fetched_at_ms) / 1000;
    if secs < 60 {
        "just now".to_string()
    } else if secs < 3_600 {
        let m = secs / 60;
        if m == 1 { "1 minute ago".into() } else { format!("{m} minutes ago") }
    } else if secs < 86_400 {
        let h = secs / 3_600;
        if h == 1 { "1 hour ago".into() } else { format!("{h} hours ago") }
    } else {
        let d = secs / 86_400;
        if d == 1 { "1 day ago".into() } else { format!("{d} days ago") }
    }
}

pub fn stale_notice(fetched_at_ms: u64, now_ms: u64) -> String {
    format!("Saved {}; askit.fun can't be reached right now.", format_age(fetched_at_ms, now_ms))
}

fn user_agent() -> String {
    format!("OpenRig-BT-MIDI-Controller/{} (+https://askit.fun)", crate::version())
}

#[cfg(target_os = "android")]
fn fetch_wall(url: &str) -> Result<Wall, String> {
    let mut req = crate::platform::http::HttpRequest::new(url)
        .header("Accept", "application/json")
        .user_agent(user_agent());
    req.max_bytes = MAX_BYTES;
    let resp = crate::platform::http::http_get(&req)?;
    if resp.status != 200 {
        return Err(format!("HTTP {}", resp.status));
    }
    parse_shoutouts(&resp.body, now_ms())
}

#[cfg(not(target_os = "android"))]
fn fetch_wall(url: &str) -> Result<Wall, String> {
    let out = std::process::Command::new("curl")
        .args([
            "-sS",
            "-L",
            "--max-time",
            "8",
            "-A",
            &user_agent(),
            "-H",
            "Accept: application/json",
            "-w",
            "\n%{http_code}",
            url,
        ])
        .output()
        .map_err(|e| format!("curl unavailable: {e}"))?;
    if !out.status.success() {
        return Err(format!("curl exited with {}", out.status));
    }
    let bytes = out.stdout;
    let split = bytes.iter().rposition(|&b| b == b'\n').ok_or("malformed curl output")?;
    let status: u16 = std::str::from_utf8(&bytes[split + 1..])
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .ok_or("bad HTTP status")?;
    if status != 200 {
        return Err(format!("HTTP {status}"));
    }
    parse_shoutouts(&bytes[..split], now_ms())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "success": true, "total": 3, "count": 2, "page": 1, "limit": 50,
      "shoutouts": [
        { "id": 12, "name": "SynthPlayer", "message": "Awesome wireless pads!", "frequency": "recurring",
          "frequency_label": "Monthly Backer", "currency": "EUR", "amount": 10.0, "date": "2026-12-11" },
        { "id": 11, "name": "LiveRig", "message": "", "frequency": "single",
          "frequency_label": "Supporter", "currency": "USD", "amount": 25.0, "date": "2026-12-10" }
      ]
    }"#;

    #[test]
    fn parses_shoutouts_and_formats_badges_and_meta() {
        let w = parse_shoutouts(SAMPLE.as_bytes(), 1_700_000_000_000).unwrap();
        assert_eq!((w.total, w.shoutouts.len()), (3, 2));
        assert_eq!(frequency_badge(&w.shoutouts[0]), "Monthly Backer");
        assert!(is_recurring(&w.shoutouts[0]));
        assert_eq!(format_meta(&w.shoutouts[0]), "€10 · 2026-12-11");
        assert_eq!(format_meta(&w.shoutouts[1]), "$25 · 2026-12-10");
        assert!(parse_shoutouts(br#"{"success":false}"#, 0).is_err());
    }

    #[test]
    fn welcome_dismissal_and_offline_cache_persist() {
        let dir = std::env::temp_dir().join(format!("btmidi-support-test-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let state_path = dir.join("support_state.json");
        let cache_path = dir.join("supporters.json");

        let wall = parse_shoutouts(SAMPLE.as_bytes(), 1_700_000_000_000).unwrap();
        store::write_atomic(&cache_path, serde_json::to_string(&wall).unwrap().as_bytes()).unwrap();

        let mut s = Support::with_paths(state_path.clone(), cache_path.clone());
        assert!(!s.prompt_seen());
        assert_eq!(s.wall_snapshot().wall, Some(wall));
        s.dismiss_prompt();
        assert!(s.prompt_seen());

        let reloaded = Support::with_paths(state_path, cache_path);
        assert!(reloaded.prompt_seen());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
