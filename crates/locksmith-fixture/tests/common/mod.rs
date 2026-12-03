#![allow(dead_code)]
//! Shared helpers for the scanner integration tests: spawn controlled lock-holder processes.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

pub const FIXTURE: &str = env!("CARGO_BIN_EXE_locksmith-fixture");

/// A running fixture process; killed on drop.
pub struct Fixture {
    child: Child,
    pub pid: u32,
}

impl Fixture {
    pub fn spawn_exe(exe: &str, args: &[&std::ffi::OsStr]) -> Fixture {
        let mut child = Command::new(exe)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn fixture");
        let mut line = String::new();
        BufReader::new(child.stdout.as_mut().expect("stdout")).read_line(&mut line).expect("read READY");
        let pid: u32 = line
            .trim()
            .strip_prefix("READY ")
            .unwrap_or_else(|| panic!("bad fixture output {line:?}"))
            .parse()
            .expect("pid");
        assert_eq!(pid, child.id());
        Fixture { child, pid }
    }

    pub fn spawn(args: &[&std::ffi::OsStr]) -> Fixture {
        Self::spawn_exe(FIXTURE, args)
    }

    pub fn hold(paths: &[&Path]) -> Fixture {
        let mut a: Vec<&std::ffi::OsStr> = vec!["hold".as_ref()];
        a.extend(paths.iter().map(|p| p.as_os_str()));
        Self::spawn(&a)
    }

    /// Asks the fixture to exit and waits for it.
    pub fn finish(mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }

    pub fn kill_and_wait(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// A fresh empty directory under the cargo target tmp dir.
pub fn temp_dir(name: &str) -> PathBuf {
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let dir = base.join(format!("{name}-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

pub fn s(p: &Path) -> String {
    p.to_str().expect("utf8 path").to_string()
}

/// Held by the stall test for its whole duration and by tests that assert a *complete* scan:
/// a deliberately stuck handle is process-wide state and would make concurrent scans incomplete.
pub fn stall_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}
