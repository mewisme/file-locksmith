//! Minimal diagnostic log (`%LOCALAPPDATA%\FileLocksmithRS\Logs\ui.log`), size capped.

use std::io::Write;

const MAX_BYTES: u64 = 512 * 1024;

fn path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    let dir = std::path::PathBuf::from(base).join("FileLocksmithRS").join("Logs");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("ui.log"))
}

pub fn line(level: &str, msg: &str) {
    let Some(p) = path() else { return };
    if std::fs::metadata(&p).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
        let _ = std::fs::rename(&p, p.with_extension("log.old"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "{secs} {level} {msg}");
    }
}

pub fn info(msg: &str) {
    line("INFO", msg);
}
pub fn warn(msg: &str) {
    line("WARN", msg);
}
pub fn error(msg: &str) {
    line("ERROR", msg);
}
