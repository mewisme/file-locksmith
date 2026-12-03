//! Controlled lock holder for tests and benchmarks.
//!
//! Usage: `locksmith-fixture <command> [args...]` where each command is one of
//!   hold <path>...        open files (or directories) with full sharing
//!   hold-many <file> <n>  n separate handles to one file (large handle table)
//!   hold-excl <path>...   open files with no sharing at all
//!   load-dll <path>...    load each DLL as a module of this process
//!   pipe                  create a synchronous named pipe with a pending blocking read
//!                         (the classic cause of stalled handle-name queries)
//! Several commands can be combined: `hold a b -- load-dll x.dll -- pipe`.
//! Prints `READY <pid>` once everything is set up, then waits for a line on stdin
//! (or EOF) and exits.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    PIPE_ACCESS_DUPLEX, ReadFile,
};
use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_WAIT};

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let mut keep: Vec<File> = Vec::new();
    let mut raw: Vec<usize> = Vec::new();

    for group in args.split(|a| a == "--") {
        let Some((cmd, rest)) = group.split_first() else { continue };
        match cmd.to_str().unwrap_or("") {
            "hold" => {
                for p in rest {
                    if std::path::Path::new(p).is_dir() {
                        let w = wide(p);
                        // SAFETY: NUL-terminated path.
                        let h = unsafe {
                            CreateFileW(
                                w.as_ptr(),
                                0x80, // FILE_READ_ATTRIBUTES
                                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                                std::ptr::null(),
                                OPEN_EXISTING,
                                FILE_FLAG_BACKUP_SEMANTICS,
                                std::ptr::null_mut(),
                            )
                        };
                        assert_ne!(h, INVALID_HANDLE_VALUE, "cannot open dir {p:?}");
                        raw.push(h as usize);
                    } else {
                        let f = OpenOptions::new()
                            .read(true)
                            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
                            .open(p)
                            .unwrap_or_else(|e| panic!("cannot open {p:?}: {e}"));
                        keep.push(f);
                    }
                }
            }
            "hold-many" => {
                // hold-many <file> <count>: <count> separate handles to one file.
                let (p, n) = (&rest[0], rest[1].to_str().and_then(|v| v.parse::<usize>().ok()).expect("count"));
                for _ in 0..n {
                    keep.push(
                        OpenOptions::new()
                            .read(true)
                            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
                            .open(p)
                            .unwrap_or_else(|e| panic!("cannot open {p:?}: {e}")),
                    );
                }
            }
            "hold-excl" => {
                for p in rest {
                    let f = OpenOptions::new()
                        .read(true)
                        .write(true)
                        .create(true)
                        .truncate(false)
                        .share_mode(0)
                        .open(p)
                        .unwrap_or_else(|e| panic!("cannot open {p:?}: {e}"));
                    keep.push(f);
                }
            }
            "load-dll" => {
                for p in rest {
                    let w = wide(p);
                    // SAFETY: NUL-terminated path.
                    let m = unsafe { LoadLibraryW(w.as_ptr()) };
                    assert!(!m.is_null(), "cannot load {p:?}");
                }
            }
            "pipe" => {
                let name = wide(std::ffi::OsStr::new(&format!(r"\\.\pipe\locksmith-fixture-{}", std::process::id())));
                // SAFETY: NUL-terminated name; synchronous (non-overlapped) server end.
                let server = unsafe {
                    CreateNamedPipeW(
                        name.as_ptr(),
                        PIPE_ACCESS_DUPLEX,
                        PIPE_TYPE_BYTE | PIPE_WAIT,
                        1,
                        4096,
                        4096,
                        0,
                        std::ptr::null(),
                    )
                };
                assert_ne!(server, INVALID_HANDLE_VALUE);
                // SAFETY: NUL-terminated name.
                let client = unsafe {
                    CreateFileW(name.as_ptr(), 0xC000_0000, 0, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut())
                };
                assert_ne!(client, INVALID_HANDLE_VALUE);
                // SAFETY: valid server handle; the client already connected.
                unsafe { ConnectNamedPipe(server, std::ptr::null_mut()) };
                let s = server as usize;
                std::thread::spawn(move || {
                    let mut buf = [0u8; 16];
                    let mut n = 0u32;
                    // Blocks forever: nobody writes. Holds the file object lock.
                    // SAFETY: valid handle and buffer.
                    unsafe { ReadFile(s as _, buf.as_mut_ptr().cast(), 16, &mut n, std::ptr::null_mut()) };
                });
                raw.push(client as usize);
            }
            other => panic!("unknown command {other:?}"),
        }
    }

    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "READY {}", std::process::id());
    let _ = out.flush();
    drop(out);
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    for h in raw {
        // SAFETY: handles created above.
        unsafe { CloseHandle(h as _) };
    }
    drop(keep);
    std::process::exit(0);
}
