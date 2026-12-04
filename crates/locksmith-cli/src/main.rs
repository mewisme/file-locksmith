//! `FileLocksmithRSCLI`: command-line front end. Behavior mirrors PowerToys `FileLocksmithCLI`
//! (see `locksmith_core::cli`); this file only wires the OS services in.

use std::io::Write;
use std::time::{Duration, Instant};

use locksmith_core::cli::{Clock, ProcessTerminator, run_command};
use locksmith_core::model::ProcessResult;
use locksmith_windows::process::terminate;
use locksmith_windows::{Scanner, elevation};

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
