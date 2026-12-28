//! Settings and layouts on disk: `settings.json` and `layouts/<id>.json` in the app's data
//! folder. Reads happen once at start; writes go to one background writer that waits for a burst
//! of edits to settle, skips files whose bytes didn't change, and writes atomically.

use crate::model::Layout;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;

/// How long the writer waits for more changes before writing.
const SETTLE: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The layout on screen.
    pub active: String,
    /// Layout ids in the order the user sees them.
    pub order: Vec<String>,
    pub haptics: bool,
    /// Ask hosts for a short connection interval.
    pub low_latency: bool,
    /// Captions with what each control sends.
    pub show_midi: bool,
    /// The send-time readout in the play bar.
    pub latency_readout: bool,
    pub snap: bool,
    /// Require holding the Edit button for 1 second in Play mode (stage lock).
    pub lock_edit_button: bool,
    /// Swipe left or right across empty space or the top bar to switch pages.
    pub swipe_pages: bool,
    /// Face control: guess where a movement is heading, to hide the camera's delay.
    pub face_look_ahead: bool,
    /// Face control: the most pictures a second to ask the camera for.
    pub face_fps: u8,
    /// The "how to connect" card was put away.
    pub connect_help_hidden: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            active: String::new(),
            order: Vec::new(),
            haptics: true,
            low_latency: true,
            show_midi: true,
            latency_readout: false,
            snap: true,
            lock_edit_button: false,
            swipe_pages: true,
            face_look_ahead: true,
            face_fps: 60,
            connect_help_hidden: false,
        }
    }
}

enum Job {
    Write(PathBuf, Option<Vec<u8>>),
    Flush(Sender<()>),
}

pub struct Store {
    dir: PathBuf,
    tx: Sender<Job>,
}

impl Store {
    /// Opens the data folder: the settings and every layout in it (damaged files are set aside
    /// and skipped).
    pub fn open(dir: PathBuf) -> (Store, Settings, Vec<Layout>) {
        let _ = std::fs::create_dir_all(dir.join("layouts"));
        let settings = read_json::<Settings>(&dir.join("settings.json")).unwrap_or_default();
        let mut layouts = Vec::new();
        if let Ok(rd) = std::fs::read_dir(dir.join("layouts")) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "json") {
                    if let Some(mut l) = read_json::<Layout>(&p) {
                        l.sanitize();
                        if l.id.is_empty() {
                            l.id = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                        }
                        layouts.push(l);
                    }
                }
            }
        }
        // The user's order, then any not in it by name.
        let pos: HashMap<&str, usize> = settings.order.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
        layouts.sort_by(|a, b| {
            let (pa, pb) = (pos.get(a.id.as_str()), pos.get(b.id.as_str()));
            match (pa, pb) {
                (Some(x), Some(y)) => x.cmp(y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => a.name.cmp(&b.name),
            }
        });
        let (tx, rx) = channel::<Job>();
        std::thread::Builder::new()
            .name("btmidi-store".into())
            .spawn(move || {
                let mut pending: HashMap<PathBuf, Option<Vec<u8>>> = HashMap::new();
                let mut flushers: Vec<Sender<()>> = Vec::new();
                loop {
                    let job = if pending.is_empty() && flushers.is_empty() { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { rx.recv_timeout(SETTLE) };
                    match job {
                        Ok(Job::Write(p, b)) => {
                            pending.insert(p, b);
                        }
                        Ok(Job::Flush(done)) => {
                            flushers.push(done);
                            write_all(&mut pending);
                            for f in flushers.drain(..) {
                                let _ = f.send(());
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => write_all(&mut pending),
                        Err(RecvTimeoutError::Disconnected) => {
                            write_all(&mut pending);
                            break;
                        }
                    }
                }
            })
            .ok();
        (Store { dir, tx }, settings, layouts)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn layout_path(&self, id: &str) -> PathBuf {
        let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
        self.dir.join("layouts").join(format!("{safe}.json"))
    }

    pub fn save_settings(&self, s: &Settings) {
        if let Ok(b) = serde_json::to_vec_pretty(s) {
            let _ = self.tx.send(Job::Write(self.dir.join("settings.json"), Some(b)));
        }
    }

    pub fn save_layout(&self, l: &Layout) {
        if let Ok(b) = serde_json::to_vec_pretty(l) {
            let _ = self.tx.send(Job::Write(self.layout_path(&l.id), Some(b)));
        }
    }

    pub fn delete_layout(&self, id: &str) {
        let _ = self.tx.send(Job::Write(self.layout_path(id), None));
    }

    /// Writes everything pending now and waits (at most `timeout`): before the app may be
    /// stopped.
    pub fn flush(&self, timeout: Duration) {
        let (done, wait) = channel();
        if self.tx.send(Job::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(timeout);
        }
    }
}

fn read_json<T: serde::de::DeserializeOwned>(p: &Path) -> Option<T> {
    match read_json_or_set_aside::<T>(p) {
        Ok(v) => v,
        Err(e) => {
            log::warn!("{}: {e}", p.display());
            None
        }
    }
}

fn write_all(pending: &mut HashMap<PathBuf, Option<Vec<u8>>>) {
    for (p, bytes) in pending.drain() {
        match bytes {
            Some(b) => {
                if std::fs::read(&p).is_ok_and(|old| old == b) {
                    continue;
                }
                if let Err(e) = write_atomic(&p, &b) {
                    log::warn!("Couldn't save {}: {e}", p.display());
                }
            }
            None => {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
}

/// Reads and parses JSON from `path`. Missing files return `Ok(None)`. Malformed files are moved
/// aside to `<path>.corrupt-<unix>` so the app starts cleanly without losing the raw bytes.
fn read_json_or_set_aside<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    match serde_json::from_slice(&bytes) {
        Ok(v) => Ok(Some(v)),
        Err(e) => {
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let mut backup = path.as_os_str().to_os_string();
            backup.push(format!(".corrupt-{ts}"));
            let _ = std::fs::rename(path, PathBuf::from(backup));
            Err(format!("corrupt JSON moved aside: {e}"))
        }
    }
}

/// Writes `bytes` to a sibling temp file, syncs it, and atomically replaces `path`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path).or_else(|_| {
        let _ = std::fs::remove_file(path);
        std::fs::rename(&tmp, path)
    })
}

/// Sanitizes a display name for use as a file stem across Windows, macOS, Linux and Android.
pub fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches([' ', '.']);
    if trimmed.is_empty() {
        "layout".into()
    } else {
        trimmed.chars().take(64).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_and_settings_survive_a_restart_in_order() {
        let dir = std::env::temp_dir().join(format!("btmidi-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        {
            let (store, mut s, layouts) = Store::open(dir.clone());
            assert!(layouts.is_empty());
            let mut a = crate::templates::footswitch();
            a.name = "Zeta".into();
            let b = crate::templates::mixer();
            store.save_layout(&a);
            store.save_layout(&b);
            s.order = vec![a.id.clone(), b.id.clone()];
            s.active = b.id.clone();
            s.haptics = false;
            store.save_settings(&s);
            store.flush(Duration::from_secs(2));
        }
        let (store, s, layouts) = Store::open(dir.clone());
        assert!(!s.haptics);
        assert_eq!(layouts.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), vec!["Zeta", "Mixer"]);
        store.delete_layout(&layouts[0].id);
        store.flush(Duration::from_secs(2));
        let (_, _, layouts) = Store::open(dir.clone());
        assert_eq!(layouts.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
