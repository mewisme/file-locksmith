#![cfg(windows)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use locksmith_ipc::{launch_inherited, parse_args, receive, testing};

const PROBE: &str = env!("CARGO_BIN_EXE_locksmith-ipc-probe");

fn wait_for(p: &PathBuf) -> String {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        if let Ok(s) = std::fs::read_to_string(p)
            && !s.is_empty()
        {
            return s;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("probe produced no output")
}

#[test]
fn inherited_handle_carries_all_paths_including_unicode() {
    let paths: Vec<String> = vec![r"C:\a b\c.txt".into(), "C:\\файл-😀.txt".into(), r"\\?\C:\long".into()];
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("inh-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("probe.exe");
    std::fs::copy(PROBE, &exe).unwrap();
    launch_inherited(&exe, 0, &paths).expect("launch");
    let got = wait_for(&dir.join("probe-out.txt"));
    let mut lines = got.lines();
    assert_eq!(lines.next(), Some("OK"));
    assert_eq!(lines.map(str::to_string).collect::<Vec<_>>(), paths);
}

#[test]
fn concurrent_invocations_do_not_interfere() {
    // Distinct payloads launched at the same time must each reach their own process.
    // Each probe writes to probe-out.txt next to the exe, so serialize reads by launching one
    // payload per probe copy.
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("conc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let handles: Vec<_> = (0..8)
        .map(|i| {
            let dir = dir.clone();
            std::thread::spawn(move || {
                let sub = dir.join(format!("p{i}"));
                std::fs::create_dir_all(&sub).unwrap();
                let exe = sub.join("probe.exe");
                std::fs::copy(PROBE, &exe).unwrap();
                let paths = vec![format!(r"C:\payload\{i}\one"), format!(r"C:\payload\{i}\two")];
                launch_inherited(&exe, 0, &paths).unwrap();
                let got = wait_for(&sub.join("probe-out.txt"));
                let lines: Vec<String> = got.lines().skip(1).map(str::to_string).collect();
                assert_eq!(lines, paths);
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
}

#[test]
fn named_request_is_readable_once_and_flags_consumption() {
    let paths: Vec<String> = vec![r"C:\one".into(), r"D:\two\three".into()];
    let req = testing::create_named(&paths).expect("create");
    assert!(!req.consumed());
    let args: Vec<String> = ["--request-name", &req.name, &req.len.to_string()].map(String::from).to_vec();
    let src = parse_args(&args).unwrap().expect("source");
    let got = receive(src).expect("receive");
    assert_eq!(got.paths, paths);
    assert!(req.consumed());
}

#[test]
fn bad_arguments_are_rejected() {
    let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(parse_args(&a(&["--request-handle"])).is_err());
    assert!(parse_args(&a(&["--request-handle", "zz", "5"])).is_err());
    assert!(parse_args(&a(&["--request-handle", "0x10", "999999999999"])).is_err());
    assert!(parse_args(&a(&["--request-name", "Global\\evil", "5"])).is_err());
    assert!(parse_args(&a(&["C:\\just\\a\\path"])).unwrap().is_none());
}

#[test]
fn bogus_inherited_handle_value_fails_cleanly() {
    let args = ["--request-handle", "0x7fff0", "16"].map(String::from).to_vec();
    let src = parse_args(&args).unwrap().unwrap();
    assert!(receive(src).is_err());
}

#[test]
fn oversized_request_is_refused() {
    let big: Vec<String> = (0..100_001).map(|i| i.to_string()).collect();
    assert!(launch_inherited(std::path::Path::new(PROBE), 0, &big).is_err());
}
