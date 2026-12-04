//! End-to-end tests of the real `FileLocksmithRSCLI` executable against fixture processes.

mod common;

use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use common::*;

fn cli() -> &'static PathBuf {
    static CLI: OnceLock<PathBuf> = OnceLock::new();
    CLI.get_or_init(|| {
        let exe = PathBuf::from(FIXTURE).with_file_name("FileLocksmithRSCLI.exe");
        // Always (re)build: a leftover binary from an earlier checkout would silently test old behavior.
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = Command::new(cargo).args(["build", "-p", "locksmith-cli"]).status().expect("cargo build");
        assert!(status.success());
        exe
    })
}

fn run(args: &[&str]) -> Output {
    Command::new(cli()).args(args).output().expect("run cli")
}

fn text(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).expect("utf8 output")
}

#[test]
fn no_arguments_prints_usage_and_exits_one() {
    let o = run(&[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o).starts_with("Usage: FileLocksmithRSCLI.exe [options] <path1> [path2] ...\r\n"));
}

#[test]
fn about_prints_version_author_and_repository() {
    let o = run(&["--about"]);
    assert_eq!(o.status.code(), Some(0));
    let expected = format!(
        "FileLocksmithRS {}\r\nBy Mew\r\nhttps://github.com/mewisme/file-locksmith\r\n",
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(text(&o), expected);
}

#[test]
fn help_exits_zero() {
    assert_eq!(run(&["--help"]).status.code(), Some(0));
}

#[test]
fn json_text_and_crlf_output() {
    let dir = temp_dir("cli-json");
    let f = dir.join("файл-😀.txt");
    std::fs::write(&f, "x").unwrap();
    let fx = Fixture::hold(&[&f]);

    let o = run(&["--json", &s(&f)]);
    assert_eq!(o.status.code(), Some(0));
    let json = text(&o);
    let user = json.split("\"user\":\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    let escaped = s(&f).replace('\\', "\\\\");
    assert_eq!(
        json,
        format!(
            "{{\"processes\":[{{\"pid\":{},\"name\":\"locksmith-fixture.exe\",\"user\":\"{user}\",\"files\":[\"{escaped}\"]}}]}}\r\n",
            fx.pid
        )
    );

    let o = run(&[&s(&f)]);
    let t = text(&o);
    assert!(t.starts_with("PID\tUser\tProcess\r\n"), "{t:?}");
    assert!(t.contains(&format!("{}\t{user}\tlocksmith-fixture.exe\r\n", fx.pid)));
}

#[test]
fn nothing_found_message_and_missing_paths_error() {
    let dir = temp_dir("cli-none");
    let f = dir.join("free.txt");
    std::fs::write(&f, "x").unwrap();
    let o = run(&[&s(&f)]);
    assert_eq!((o.status.code(), text(&o).as_str()), (Some(0), "No processes found locking the file(s).\r\n"));
    let o = run(&["--json"]);
    assert_eq!((o.status.code(), text(&o).as_str()), (Some(1), "Error: No paths specified.\r\n"));
    let o = run(&["x", "--timeout", "abc"]);
    assert_eq!((o.status.code(), text(&o).as_str()), (Some(1), "Error: Invalid timeout value.\r\n"));
}

#[test]
fn kill_terminates_the_locking_process_only() {
    let dir = temp_dir("cli-kill");
    let f = dir.join("a.txt");
    let other = dir.join("b.txt");
    std::fs::write(&f, "x").unwrap();
    std::fs::write(&other, "x").unwrap();
    let mut victim = Fixture::hold(&[&f]);
    let bystander = Fixture::hold(&[&other]);

    let o = run(&["--kill", &s(&f)]);
    assert_eq!(o.status.code(), Some(0));
    let t = text(&o);
    assert!(t.starts_with(&format!("Terminated process {} (locksmith-fixture.exe)\r\n", victim.pid)), "{t:?}");
    assert!(t.ends_with("No processes found locking the file(s).\r\n"), "rescan shows nothing left: {t:?}");
    victim.kill_and_wait();

    // The unrelated process is still alive and still locking its file.
    let o = run(&["--json", &s(&other)]);
    assert!(text(&o).contains(&format!("\"pid\":{}", bystander.pid)));
}

#[test]
fn wait_returns_once_unlocked() {
    let dir = temp_dir("cli-wait");
    let f = dir.join("a.txt");
    std::fs::write(&f, "x").unwrap();
    let fx = Fixture::hold(&[&f]);
    let path = s(&f);
    let t = Instant::now();
    let waiter = std::thread::spawn(move || run(&["--wait", &path]));
    std::thread::sleep(Duration::from_millis(800));
    fx.finish();
    let o = waiter.join().unwrap();
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(text(&o), "Waiting for files to be unlocked...\r\nFiles unlocked.\r\n");
    assert!(t.elapsed() >= Duration::from_millis(800));
}

#[test]
fn wait_times_out_with_exit_one() {
    let dir = temp_dir("cli-timeout");
    let f = dir.join("a.txt");
    std::fs::write(&f, "x").unwrap();
    let _fx = Fixture::hold(&[&f]);
    let t = Instant::now();
    let o = run(&["--wait", "--timeout", "300", &s(&f)]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(text(&o), "Waiting for files to be unlocked...\r\nTimeout waiting for files to be unlocked.\r\n");
    assert!(t.elapsed() < Duration::from_secs(5));
}

#[test]
fn concurrent_invocations_all_succeed() {
    let dir = temp_dir("cli-conc");
    let f = dir.join("a.txt");
    std::fs::write(&f, "x").unwrap();
    let fx = Fixture::hold(&[&f]);
    let p = s(&f);
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let p = p.clone();
            std::thread::spawn(move || run(&["--json", &p]))
        })
        .collect();
    for h in handles {
        assert!(text(&h.join().unwrap()).contains(&format!("\"pid\":{}", fx.pid)));
    }
}
