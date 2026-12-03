//! Result model shared by the scanner, CLI and UI.

use std::cmp::Ordering;

/// One process that holds one or more of the queried paths open (or has a queried
/// file loaded as a module).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessResult {
    /// Image name as reported by the system process list (e.g. `notepad.exe`).
    pub name: String,
    pub pid: u32,
    /// Account name of the process owner; empty when it could not be determined.
    pub user: String,
    /// Matching files as normal (DOS) paths: sorted, de-duplicated.
    pub files: Vec<String>,
    /// Process creation time (FILETIME ticks); `0` if unknown. Together with `pid`
    /// it identifies the process instance, protecting against PID reuse.
    pub start_time: u64,
}

impl ProcessResult {
    pub fn new(name: impl Into<String>, pid: u32, user: impl Into<String>, files: Vec<String>) -> Self {
        Self { name: name.into(), pid, user: user.into(), files, start_time: 0 }
    }
}

/// Compares strings by UTF-16 code unit order, matching `std::set<std::wstring>` in the
/// original implementation (differs from UTF-8/code point order only around surrogates).
pub fn cmp_utf16(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Sorts into UTF-16 order and removes duplicates.
pub fn sort_dedup_files(files: &mut Vec<String>) {
    files.sort_unstable_by(|a, b| cmp_utf16(a, b));
    files.dedup();
}

/// How trustworthy a scan result is. The UI and the CLI keep the original
/// presentation (an incomplete scan looks like a normal one) but callers can tell a
/// genuinely empty result from a degraded one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanStatus {
    /// Hard failure: no meaningful data was collected (e.g. the handle table could not
    /// be read). The process list is then empty regardless of what is locked.
    pub failure: Option<String>,
    /// File handles whose name query made no progress within the stall timeout and
    /// were therefore skipped.
    pub stalled_handles: u32,
    /// Handles skipped because the holding process could not be opened
    /// (typically protected or higher-privileged processes).
    pub inaccessible_handles: u32,
    /// Processes whose handle table was not examined.
    pub inaccessible_processes: u32,
    /// Query paths that could not be resolved to a kernel name (missing or inaccessible).
    pub unresolved_paths: u32,
    /// Processes whose module list could not be read.
    pub module_enum_failures: u32,
}

impl ScanStatus {
    /// `true` when no data source was degraded in a way that can hide a lock held
    /// by an *accessible* process. Inaccessible processes are expected without
    /// elevation and are tracked separately.
    pub fn is_complete(&self) -> bool {
        self.failure.is_none() && self.stalled_handles == 0 && self.unresolved_paths == 0
    }
}

/// A scan result with its quality indicator.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub processes: Vec<ProcessResult>,
    pub status: ScanStatus,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_order_differs_from_utf8_order() {
        // U+FFFF (BMP) vs U+10000 (surrogate pair D800 DC00): UTF-16 order puts the
        // supplementary char first, UTF-8/code point order puts it last.
        let bmp = "\u{FFFF}";
        let supp = "\u{10000}";
        assert_eq!(bmp.cmp(supp), Ordering::Less);
        assert_eq!(cmp_utf16(bmp, supp), Ordering::Greater);
    }

    #[test]
    fn sort_dedup() {
        let mut v = vec!["b".to_string(), "a".into(), "b".into()];
        sort_dedup_files(&mut v);
        assert_eq!(v, ["a", "b"]);
    }
}
