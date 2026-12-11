//! Logging to logcat and panics to `<data_dir>/crash.log`.

use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 256 * 1024;

pub(crate) fn init_logging(tag: &str) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag(tag.replace('\0', "")),
    );
}

pub(crate) fn install_panic_hook(product: String, version: String, data_dir: PathBuf) {
    let path = data_dir.join("crash.log");
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        let bt = std::backtrace::Backtrace::force_capture();
        log::error!("panic on thread '{name}': {info}\n{bt}");
        let ts = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let entry = format!("unix:{ts}  {product} v{version}  panic on thread '{name}': {info}\n{bt}\n\n");
        append(&path, entry.as_bytes());
    }));
}

fn append(path: &PathBuf, bytes: &[u8]) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        let _ = std::fs::rename(path, path.with_extension("log.old"));
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(bytes);
        let _ = f.sync_data();
    }
}
