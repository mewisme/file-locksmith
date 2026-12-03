//! The command-line behavior of the original `FileLocksmithCLI`, abstracted from the OS
//! so it can be unit tested with mocks (as the original `CLILogic.cpp` is).

use crate::json::processes_to_json;
use crate::model::ProcessResult;
use crate::strings::*;

/// Interval between polls in `--wait` mode.
pub const WAIT_POLL_MS: u64 = 200;

pub trait ProcessFinder {
    fn find(&mut self, paths: &[String]) -> Vec<ProcessResult>;
}

pub trait ProcessTerminator {
    /// Terminates exactly the given process instance. `true` on success.
    fn terminate(&mut self, process: &ProcessResult) -> bool;
}

pub trait Clock {
    fn now_ms(&mut self) -> u64;
    fn sleep_ms(&mut self, ms: u64);
}

#[derive(Debug, PartialEq, Eq)]
pub struct CommandResult {
    pub exit_code: i32,
    /// Output with `\n` line endings.
    pub output: String,
    /// `help`, `query`, `query-json`, `query-wait` or `kill` (telemetry names in the original).
    pub command_name: &'static str,
}

/// `std::stoi` semantics: leading whitespace, optional sign, decimal digits, trailing
/// garbage ignored; no digits or out-of-range is an error.
pub fn parse_stoi(s: &str) -> Option<i32> {
    let t = s.trim_start_matches([' ', '\t', '\n', '\u{b}', '\u{c}', '\r']);
    let (neg, digits) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let end = digits.bytes().take_while(u8::is_ascii_digit).count();
    if end == 0 {
        return None;
    }
    let v: i64 = digits[..end].parse::<i64>().ok()?;
    let v = if neg { -v } else { v };
    i32::try_from(v).ok()
}

fn text_output(results: &[ProcessResult]) -> String {
    if results.is_empty() {
        return CLI_NO_PROCESSES.to_string();
    }
    let mut s = String::from(CLI_HEADER);
    for r in results {
        s.push_str(&format!("{}\t{}\t{}\n", r.pid, r.user, r.name));
    }
    s
}

fn kill_all(results: &[ProcessResult], terminator: &mut dyn ProcessTerminator) -> String {
    let mut s = String::new();
    for r in results {
        if terminator.terminate(r) {
            s.push_str(&cli_terminated(r.pid, &r.name));
        } else {
            s.push_str(&cli_failed_terminate(r.pid, &r.name));
        }
    }
    s
}

/// Runs the CLI. `args` excludes the program name.
pub fn run_command(
    args: &[String],
    finder: &mut dyn ProcessFinder,
    terminator: &mut dyn ProcessTerminator,
    clock: &mut dyn Clock,
) -> CommandResult {
    let fail = |output: &str, command_name| CommandResult { exit_code: 1, output: output.to_string(), command_name };

    if args.is_empty() {
        return fail(CLI_USAGE, "help");
    }

    let (mut json, mut kill, mut wait) = (false, false, false);
    let mut timeout_ms: i32 = -1;
    let mut paths: Vec<String> = Vec::new();

    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => json = true,
            "--kill" => kill = true,
            "--wait" => wait = true,
            "--timeout" => match it.next() {
                Some(v) => match parse_stoi(v) {
                    Some(t) => timeout_ms = t,
                    None => return fail(CLI_ERROR_INVALID_TIMEOUT, "query-wait"),
                },
                None => return fail(CLI_ERROR_TIMEOUT_ARG, "query-wait"),
            },
            "--help" => {
                return CommandResult { exit_code: 0, output: CLI_USAGE.to_string(), command_name: "help" };
            }
            _ => paths.push(arg.clone()),
        }
    }

    if paths.is_empty() {
        return fail(CLI_ERROR_NO_PATHS, "query");
    }

    if wait {
        let mut out = String::new();
        if json {
            out.push_str(CLI_WARN_JSON_WAIT);
        }
        out.push_str(CLI_WAITING);
        let start = clock.now_ms();
        loop {
            if finder.find(&paths).is_empty() {
                out.push_str(CLI_UNLOCKED);
                break;
            }
            if timeout_ms >= 0 && clock.now_ms().saturating_sub(start) > timeout_ms as u64 {
                out.push_str(CLI_TIMEOUT);
                return CommandResult { exit_code: 1, output: out, command_name: "query-wait" };
            }
            clock.sleep_ms(WAIT_POLL_MS);
        }
        return CommandResult { exit_code: 0, output: out, command_name: "query-wait" };
    }

    let mut results = finder.find(&paths);
    let mut out = String::new();
    if kill {
        out.push_str(&kill_all(&results, terminator));
        results = finder.find(&paths);
    }
    if json {
        out.push_str(&processes_to_json(&results));
        out.push('\n');
    } else {
        out.push_str(&text_output(&results));
    }
    let command_name = if kill {
        "kill"
    } else if json {
        "query-json"
    } else {
        "query"
    };
    CommandResult { exit_code: 0, output: out, command_name }
}

#[cfg(test)]
mod tests;
