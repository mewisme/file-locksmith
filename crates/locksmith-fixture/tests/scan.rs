//! End-to-end scanner tests against controlled fixture processes.

mod common;

use std::time::{Duration, Instant};

use common::*;
use locksmith_core::ProcessResult;
use locksmith_windows::{ScanOptions, Scanner};

fn scan(paths: &[String]) -> locksmith_core::ScanReport {
    Scanner::default().scan(paths)
}

fn find(r: &locksmith_core::ScanReport, pid: u32) -> Option<&ProcessResult> {
    r.processes.iter().find(|p| p.pid == pid)
}

#[test]
fn one_file_one_process_with_metadata() {
    let _serial = stall_lock();
    let dir = temp_dir("one");
    let f = dir.join("a.txt");
    std::fs::write(&f, "x").unwrap();
    let fx = Fixture::hold(&[&f]);

    let r = scan(&[s(&f)]);
    assert!(r.status.is_complete(), "{:?}", r.status);
    let p = find(&r, fx.pid).expect("fixture found");
    assert_eq!(p.name, "locksmith-fixture.exe");
    assert_eq!(p.files, [s(&f)]);
    assert!(!p.user.is_empty(), "owner resolved");
    assert_ne!(p.start_time, 0);
    // Nothing else may lock this brand-new file.
    assert_eq!(r.processes.len(), 1, "{:?}", r.processes);
}

#[test]
fn many_handles_to_one_file_collapse_to_one_entry() {
    let dir = temp_dir("dup");
    let f = dir.join("a.txt");
    std::fs::write(&f, "x").unwrap();
    let fx = Fixture::hold(&[&f, &f, &f]);
    let r = scan(&[s(&f)]);
    let p = find(&r, fx.pid).unwrap();
    assert_eq!(p.files.len(), 1);
}

#[test]
fn two_processes_lock_the_same_file() {
    let dir = temp_dir("two");
    let f = dir.join("a.txt");
    std::fs::write(&f, "x").unwrap();
    let a = Fixture::hold(&[&f]);
    let b = Fixture::hold(&[&f]);
    let r = scan(&[s(&f)]);
    assert!(find(&r, a.pid).is_some() && find(&r, b.pid).is_some());
    assert_eq!(r.processes.len(), 2);
}

#[test]
fn multiple_files_different_processes_and_one_process_many_files() {
    let dir = temp_dir("multi");
    let (f1, f2, f3) = (dir.join("1.txt"), dir.join("2.txt"), dir.join("3.txt"));
    for f in [&f1, &f2, &f3] {
        std::fs::write(f, "x").unwrap();
    }
    let a = Fixture::hold(&[&f1, &f2]);
    let b = Fixture::hold(&[&f3]);
    let r = scan(&[s(&f1), s(&f2), s(&f3)]);
    let pa = find(&r, a.pid).unwrap();
    let pb = find(&r, b.pid).unwrap();
    let mut expect = vec![s(&f1), s(&f2)];
    expect.sort();
    assert_eq!(pa.files, expect);
    assert_eq!(pb.files, [s(&f3)]);
    // Query only f3: A must not appear.
    let r = scan(&[s(&f3)]);
    assert!(find(&r, a.pid).is_none() && find(&r, b.pid).is_some());
}

#[test]
fn directory_query_matches_descendants_recursively() {
    let dir = temp_dir("rec");
    let sub = dir.join("sub").join("deeper");
    std::fs::create_dir_all(&sub).unwrap();
    let deep = sub.join("x.txt");
    std::fs::write(&deep, "x").unwrap();
    let sibling = temp_dir("rec-sibling").join("y.txt");
    std::fs::write(&sibling, "y").unwrap();

    let a = Fixture::hold(&[&deep]);
    let b = Fixture::hold(&[&sibling]);
    let r = scan(&[s(&dir)]);
    let p = find(&r, a.pid).expect("descendant file found via directory query");
    assert_eq!(p.files, [s(&deep)], "path = query dir + remainder");
    assert!(find(&r, b.pid).is_none(), "unrelated tree not matched");
}

#[test]
fn directory_handle_itself_is_a_match() {
    let dir = temp_dir("dirh");
    let fx = Fixture::hold(&[&dir]);
    let r = scan(&[s(&dir)]);
    let p = find(&r, fx.pid).unwrap();
    assert_eq!(p.files, [s(&dir)]);
}

#[test]
fn sibling_with_common_string_prefix_is_not_a_descendant() {
    let base = temp_dir("prefix");
    let a = base.join("proj");
    let b = base.join("proj2");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let fb = b.join("f.txt");
    std::fs::write(&fb, "x").unwrap();
    let fx = Fixture::hold(&[&fb]);
    let r = scan(&[s(&a)]);
    assert!(find(&r, fx.pid).is_none());
    let r = scan(&[s(&b)]);
    assert!(find(&r, fx.pid).is_some());
}

#[test]
fn query_case_differs_from_disk_and_path_is_reported_as_typed() {
    let dir = temp_dir("Case");
    let f = dir.join("MixedCase.TXT");
    std::fs::write(&f, "x").unwrap();
    let fx = Fixture::hold(&[&f]);
    let typed = s(&f).to_lowercase();
    let r = scan(std::slice::from_ref(&typed));
    let p = find(&r, fx.pid).expect("case-insensitive");
    assert_eq!(p.files, [typed]);
}

#[test]
fn unicode_and_emoji_paths() {
    let dir = temp_dir("uni");
    let f = dir.join("файл-😀-ünï.txt");
    std::fs::write(&f, "x").unwrap();
    let fx = Fixture::hold(&[&f]);
    let r = scan(&[s(&f)]);
    assert_eq!(find(&r, fx.pid).unwrap().files, [s(&f)]);
}

#[test]
fn long_path_beyond_max_path() {
    let mut dir = temp_dir("long");
    for _ in 0..6 {
        dir = dir.join("a".repeat(60));
    }
    let verbatim = format!(r"\\?\{}", s(&dir));
    std::fs::create_dir_all(&verbatim).unwrap();
    let f = std::path::PathBuf::from(format!(r"{verbatim}\file.txt"));
    std::fs::write(&f, "x").unwrap();
    assert!(s(&f).len() > 260);
    let fx = Fixture::hold(&[&f]);
    let r = scan(&[s(&f)]);
    assert_eq!(find(&r, fx.pid).unwrap().files, [s(&f)]);
}

#[test]
fn loaded_dll_is_detected_as_module() {
    let dir = temp_dir("dll");
    let dll = dir.join("msftedit-copy.dll");
    std::fs::copy(r"C:\Windows\System32\msftedit.dll", &dll).unwrap();
    let fx = Fixture::spawn(&["load-dll".as_ref(), dll.as_os_str()]);
    let r = scan(&[s(&dll)]);
    let p = find(&r, fx.pid).expect("module holder found");
    assert_eq!(p.files, [s(&dll)]);
}

#[test]
fn running_executable_image_is_detected() {
    let dir = temp_dir("exe");
    let exe = dir.join("copy.exe");
    std::fs::copy(FIXTURE, &exe).unwrap();
    let fx = Fixture::spawn_exe(&s(&exe), &["hold".as_ref()]);
    let r = scan(&[s(&exe)]);
    let p = find(&r, fx.pid).expect("process running the exe is a locker");
    assert_eq!(p.files, [s(&exe)]);
}

#[test]
fn drive_root_query_finds_holder() {
    let dir = temp_dir("root");
    let f = dir.join("a.txt");
    std::fs::write(&f, "x").unwrap();
    let fx = Fixture::hold(&[&f]);
    let root = format!("{}\\", &s(&f)[..2]);
    let r = scan(&[root]);
    let p = find(&r, fx.pid).expect("found under drive root");
    assert!(p.files.contains(&s(&f)), "{:?}", p.files);
    // The fixture's executable and working directory live on this drive too.
    assert!(!p.files.is_empty());
}

#[test]
fn nonexistent_path_is_empty_but_flagged_incomplete() {
    let r = scan(&[r"C:\definitely\not\here\nope.txt".to_string()]);
    assert!(r.processes.is_empty());
    assert_eq!(r.status.unresolved_paths, 1);
    assert!(!r.status.is_complete());
}

#[test]
fn unlocked_file_yields_genuinely_empty_complete_result() {
    let _serial = stall_lock();
    let dir = temp_dir("free");
    let f = dir.join("a.txt");
    std::fs::write(&f, "x").unwrap();
    let r = scan(&[s(&f)]);
    assert!(r.processes.is_empty());
    assert!(r.status.is_complete());
}

#[test]
fn exited_process_disappears_between_scans() {
    let dir = temp_dir("exit");
    let f = dir.join("a.txt");
    std::fs::write(&f, "x").unwrap();
    let fx = Fixture::hold(&[&f]);
    let pid = fx.pid;
    assert!(find(&scan(&[s(&f)]), pid).is_some());
    fx.finish();
    assert!(find(&scan(&[s(&f)]), pid).is_none());
}

#[test]
fn legacy_and_optimized_strategies_agree() {
    let _serial = stall_lock();
    let dir = temp_dir("agree");
    let f = dir.join("a.txt");
    std::fs::write(&f, "x").unwrap();
    let dll = dir.join("v.dll");
    std::fs::copy(r"C:\Windows\System32\msftedit.dll", &dll).unwrap();
    let a = Fixture::hold(&[&f]);
    let b = Fixture::spawn(&["load-dll".as_ref(), dll.as_os_str()]);
    let paths = [s(&dir)];
    let new = Scanner::default().scan(&paths);
    let old = Scanner::new(ScanOptions::legacy()).scan(&paths);
    let key = |r: &locksmith_core::ScanReport| {
        let mut v: Vec<_> = r.processes.iter().map(|p| (p.pid, p.files.clone())).collect();
        v.sort();
        v
    };
    assert_eq!(key(&new), key(&old));
    assert!(find(&new, a.pid).is_some() && find(&new, b.pid).is_some());
}

#[test]
fn repeated_scans_do_not_leak_handles() {
    let dir = temp_dir("leak");
    let f = dir.join("a.txt");
    std::fs::write(&f, "x").unwrap();
    let _fx = Fixture::hold(&[&f]);
    let sc = Scanner::default();
    let paths = [s(&f)];
    let _ = sc.scan(&paths);
    let before = own_handle_count();
    for _ in 0..25 {
        let _ = sc.scan(&paths);
    }
    let after = own_handle_count();
    assert!(after <= before + 2, "handles {before} -> {after}");
}

fn own_handle_count() -> u32 {
    // Counted through the scanner's own view of this process is overkill; use the Win32 API via std FFI.
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessHandleCount(h: isize, n: *mut u32) -> i32;
    }
    let mut n = 0u32;
    // SAFETY: pseudo handle and valid out pointer.
    unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut n) };
    n
}

#[test]
fn concurrent_scans_are_consistent() {
    let dir = temp_dir("conc");
    let f = dir.join("a.txt");
    std::fs::write(&f, "x").unwrap();
    let fx = Fixture::hold(&[&f]);
    let paths = [s(&f)];
    std::thread::scope(|sc| {
        let hs: Vec<_> = (0..6)
            .map(|_| sc.spawn(|| Scanner::default().scan(&paths).processes.iter().any(|p| p.pid == fx.pid)))
            .collect();
        for h in hs {
            assert!(h.join().unwrap());
        }
    });
}

#[test]
fn rapid_process_churn_does_not_break_scans() {
    let dir = temp_dir("churn");
    let f = dir.join("a.txt");
    std::fs::write(&f, "x").unwrap();
    let stable = Fixture::hold(&[&f]);
    let stop = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|sc| {
        sc.spawn(|| {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = std::process::Command::new(FIXTURE).arg("bogus-command-exits-fast").output();
            }
        });
        for _ in 0..10 {
            let r = scan(&[s(&f)]);
            assert!(find(&r, stable.pid).is_some());
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
    });
}

mod stall {
    use super::*;
    use std::sync::{Arc, Condvar, Mutex};

    /// Blocks queries of every handle owned by one process until released.
    struct Gate {
        target: Mutex<Option<u32>>,
        released: (Mutex<bool>, Condvar),
    }

    fn hook(g: Arc<Gate>) -> locksmith_windows::StallHook {
        locksmith_windows::StallHook(Arc::new(move |pid, handle| {
            if *g.target.lock().unwrap() == Some(pid) && handle != 0 {
                let (m, cv) = &g.released;
                let mut done = m.lock().unwrap();
                while !*done {
                    done = cv.wait(done).unwrap();
                }
            }
        }))
    }

    #[test]
    fn stalled_query_is_isolated_reported_and_cleaned_up() {
        let _serial = stall_lock();
        let dir = temp_dir("stall");
        let (f1, f2) = (dir.join("1.txt"), dir.join("2.txt"));
        std::fs::write(&f1, "x").unwrap();
        std::fs::write(&f2, "x").unwrap();
        let fx = Fixture::hold(&[&f1, &f2]);

        let gate = Arc::new(Gate { target: Mutex::new(Some(fx.pid)), released: (Mutex::new(false), Condvar::new()) });
        let opts = ScanOptions {
            stall_timeout: Duration::from_millis(100),
            stall_hook: Some(hook(gate.clone())),
            ..ScanOptions::default()
        };
        let sc = Scanner::new(opts);

        let t = Instant::now();
        let r = sc.scan(&[s(&dir)]);
        let took = t.elapsed();
        assert!(took < Duration::from_secs(10), "scan must not hang: {took:?}");
        assert!(r.status.stalled_handles >= 1, "{:?}", r.status);
        assert!(!r.status.is_complete(), "a stall must mark the scan incomplete");
        assert!(find(&r, fx.pid).is_none(), "every query of that process was stuck, so it cannot be reported");

        // A second scan skips the known-stuck handle without burning another thread.
        let t = Instant::now();
        let r2 = sc.scan(&[s(&dir)]);
        assert!(t.elapsed() < Duration::from_secs(5));
        assert!(r2.status.stalled_handles >= 1);

        // Release: the abandoned worker wakes, unregisters, and the handle is queryable again.
        {
            let (m, cv) = &gate.released;
            *m.lock().unwrap() = true;
            cv.notify_all();
        }
        let mut ok = false;
        for _ in 0..50 {
            let r3 = sc.scan(&[s(&dir)]);
            if r3.status.is_complete() && find(&r3, fx.pid).map(|p| p.files.len()) == Some(2) {
                ok = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(ok, "after the stall clears the full result is reported again");
    }
}

mod terminate {
    use super::*;
    use locksmith_windows::process::{TerminateError, shell_process_id, terminate};

    #[test]
    fn terminates_exactly_the_identified_instance() {
        let dir = temp_dir("term");
        let f = dir.join("a.txt");
        std::fs::write(&f, "x").unwrap();
        let mut fx = Fixture::hold(&[&f]);
        let p = find(&scan(&[s(&f)]), fx.pid).cloned().expect("found");
        assert_ne!(p.start_time, 0);

        // A mismatching creation time means "a different process now owns this pid": refuse.
        assert_eq!(terminate(p.pid, p.start_time + 1, 0), Err(TerminateError::Gone));
        assert!(find(&scan(&[s(&f)]), fx.pid).is_some(), "still running after the refused attempt");

        assert_eq!(terminate(p.pid, p.start_time, 0), Ok(()));
        fx.kill_and_wait(); // reap
        assert_eq!(terminate(p.pid, p.start_time, 0), Err(TerminateError::Gone), "already exited");
    }

    #[test]
    fn never_terminates_the_desktop_shell() {
        // Killing the shell Explorer more than once in a short time leaves a black desktop.
        let Some(shell) = shell_process_id() else { return };
        assert_eq!(terminate(shell, 0, 0), Err(TerminateError::Shell));
        assert!(locksmith_windows::process::creation_time(shell).is_some(), "the shell is still running");
    }
}
