//! `FileLocksmithRSCLI`: command-line front end. Behavior mirrors PowerToys `FileLocksmithCLI`
//! (see `locksmith_core::cli`); this file only wires the OS services in.

use std::io::Write;
use std::time::{Duration, Instant};

use locksmith_core::cli::{Clock, ProcessTerminator, run_command};
use locksmith_core::model::ProcessResult;
use locksmith_core::strings::{APP_REPO_URL, about_text};
use locksmith_windows::process::terminate;
use locksmith_windows::{Scanner, elevation, shell_open};

struct RealTerminator;
impl ProcessTerminator for RealTerminator {
    fn terminate(&mut self, p: &ProcessResult) -> bool {
        // Exit code 0 like the original CLI's `TerminateProcess(handle, 0)`; the pid is only
        // acted on if it still names the process instance that was found.
        terminate(p.pid, p.start_time, 0).is_ok()
    }
}

struct RealClock(Instant);
impl Clock for RealClock {
    fn now_ms(&mut self) -> u64 {
        self.0.elapsed().as_millis() as u64
    }
    fn sleep_ms(&mut self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

fn main() {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();

    // Project commands that do not scan. They are reserved words: a path can never be named exactly like them.
    if args.iter().any(|a| a == "--about") {
        print!("{}", about_text().replace('\n', "\r\n"));
        return;
    }
    if args.iter().any(|a| a == "--open-repo") {
        if shell_open::open_url(APP_REPO_URL) {
            print!("Opening {APP_REPO_URL}\r\n");
        } else {
            eprint!("Could not open the browser. Project page: {APP_REPO_URL}\r\n");
            std::process::exit(1);
        }
        return;
    }

    if elevation::is_elevated() {
        // Lets an elevated run see system processes; failure only reduces coverage.
        let _ = elevation::enable_debug_privilege();
    }

    let mut finder = Scanner::default();
    let result = run_command(&args, &mut finder, &mut RealTerminator, &mut RealClock(Instant::now()));

    // The original writes through `std::wcout` in text mode, i.e. CRLF line endings.
    let out = result.output.replace('\n', "\r\n");
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
    std::process::exit(result.exit_code);
}
