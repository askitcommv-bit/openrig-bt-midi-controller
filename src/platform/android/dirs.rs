//! Android storage paths (external app folder with internal fallback, writable temp dir).

use super::AndroidApp;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static CACHE: OnceLock<PathBuf> = OnceLock::new();

pub(crate) fn cache() -> Option<&'static Path> {
    CACHE.get().map(PathBuf::as_path)
}

pub(crate) struct Dirs {
    pub data_root: PathBuf,
    pub internal_fallback: bool,
    pub cache: PathBuf,
}

pub(crate) fn set_up(app: &AndroidApp) -> Dirs {
    let internal = app.internal_data_path();
    let external = app.external_data_path().filter(|d| writable(d));
    let internal_fallback = external.is_none();
    let data_root = external
        .or_else(|| internal.clone())
        .unwrap_or_else(|| PathBuf::from("/data/local/tmp/openrig-bt-midi"));
    let cache = java_cache_dir()
        .or_else(|| internal.as_ref().and_then(|i| i.parent()).map(|p| p.join("cache")))
        .unwrap_or_else(|| data_root.join("cache"));
    let tmp = cache.join("tmp");
    let _ = std::fs::create_dir_all(&tmp);
    std::env::remove_var("APPDATA");
    std::env::set_var("XDG_DATA_HOME", &data_root);
    std::env::set_var("TMPDIR", &tmp);
    std::env::set_var("HOME", internal.as_deref().unwrap_or(&data_root));
    let _ = CACHE.set(cache.clone());
    Dirs { data_root, internal_fallback, cache }
}

fn writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".btmidi-write-probe");
    let ok = std::fs::write(&probe, b"ok").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

fn java_cache_dir() -> Option<PathBuf> {
    super::jvm::with_env(|env, j| {
        let s = env
            .call_static_method(
                super::jvm::class(&j.platform),
                "cacheDir",
                "(Landroid/content/Context;)Ljava/lang/String;",
                &[jni::objects::JValue::Object(j.app_context.as_obj())],
            )?
            .l()?;
        if s.is_null() {
            return Ok(None);
        }
        let s: String = env.get_string(&jni::objects::JString::from(s))?.into();
        Ok(Some(PathBuf::from(s)))
    })
    .ok()
    .flatten()
}
