//! Non-blocking file dialogs: rfd on desktop, Storage Access Framework on Android.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileKind {
    Open { multiple: bool },
    Save { default_name: String },
    #[allow(dead_code)]
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRequest {
    pub tag: String,
    pub kind: FileKind,
    pub title: String,
    pub filters: Vec<(String, Vec<String>)>,
    pub start_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOutcome {
    Picked(Vec<PathBuf>),
    Cancelled,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileResult {
    pub tag: String,
    pub outcome: FileOutcome,
}

static RESULTS: Mutex<Vec<FileResult>> = Mutex::new(Vec::new());

pub(crate) fn push(tag: impl Into<String>, outcome: FileOutcome) {
    RESULTS.lock().unwrap_or_else(|e| e.into_inner()).push(FileResult { tag: tag.into(), outcome });
    super::wake::wake();
}

pub fn request(req: FileRequest) {
    imp::request(req)
}

pub fn take_results() -> Vec<FileResult> {
    std::mem::take(&mut *RESULTS.lock().unwrap_or_else(|e| e.into_inner()))
}

static OPENED: Mutex<Vec<Result<PathBuf, String>>> = Mutex::new(Vec::new());

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn push_opened(item: Result<PathBuf, String>) {
    OPENED.lock().unwrap_or_else(|e| e.into_inner()).push(item);
    super::wake::wake();
}

pub fn take_opened() -> Vec<Result<PathBuf, String>> {
    std::mem::take(&mut *OPENED.lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn finish_save(path: &Path) -> Result<(), String> {
    imp::finish_save(path)
}

#[cfg(not(target_os = "android"))]
mod imp {
    use super::{push, FileKind, FileOutcome, FileRequest};
    use std::path::Path;

    pub fn request(req: FileRequest) {
        let mut dialog = rfd::FileDialog::new();
        if !req.title.is_empty() {
            dialog = dialog.set_title(&req.title);
        }
        for (name, exts) in &req.filters {
            dialog = dialog.add_filter(name, exts.as_slice());
        }
        if let Some(dir) = &req.start_dir {
            dialog = dialog.set_directory(dir);
        }
        let picked = match &req.kind {
            FileKind::Open { multiple: false } => dialog.pick_file().map(|p| vec![p]),
            FileKind::Open { multiple: true } => dialog.pick_files().filter(|v| !v.is_empty()),
            FileKind::Save { default_name } => {
                if !default_name.is_empty() {
                    dialog = dialog.set_file_name(default_name);
                }
                dialog.save_file().map(|p| vec![p])
            }
            FileKind::Folder => dialog.pick_folder().map(|p| vec![p]),
        };
        push(req.tag, picked.map_or(FileOutcome::Cancelled, FileOutcome::Picked));
    }

    pub fn finish_save(_path: &Path) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(target_os = "android")]
mod imp {
    pub use super::super::android::files::{finish_save, request};
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn mime_types(filters: &[(String, Vec<String>)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for ext in filters.iter().flat_map(|(_, exts)| exts) {
        let Some(types) = mime_for_ext(ext) else { return vec!["*/*".into()] };
        for t in types {
            if !out.iter().any(|o| o == t) {
                out.push((*t).to_string());
            }
        }
    }
    if out.is_empty() {
        out.push("*/*".into());
    }
    out
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn save_mime_type(name: &str) -> String {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .and_then(mime_for_ext)
        .map_or("application/octet-stream", |t| t[0])
        .to_string()
}

fn mime_for_ext(ext: &str) -> Option<&'static [&'static str]> {
    Some(match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "json" => &["application/json"],
        "txt" => &["text/plain"],
        "mid" | "midi" => &["audio/midi", "audio/x-midi"],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mime_helpers() {
        assert_eq!(mime_types(&[("Layout".into(), vec!["json".into()])]), vec!["application/json"]);
        assert_eq!(save_mime_type("Live.btmidi.json"), "application/json");
        assert_eq!(save_mime_type("unknown.xyz"), "application/octet-stream");
    }
}
