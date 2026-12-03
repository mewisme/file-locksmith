use super::*;

#[derive(Default)]
struct Finder {
    /// Results returned per call, last one repeated.
    script: Vec<Vec<ProcessResult>>,
    calls: usize,
    seen: Vec<Vec<String>>,
}
impl ProcessFinder for Finder {
    fn find(&mut self, paths: &[String]) -> Vec<ProcessResult> {
        self.seen.push(paths.to_vec());
        let i = self.calls.min(self.script.len() - 1);
        self.calls += 1;
        self.script[i].clone()
    }
}
#[derive(Default)]
struct Term {
    ok: bool,
    killed: Vec<u32>,
}
impl ProcessTerminator for Term {
    fn terminate(&mut self, p: &ProcessResult) -> bool {
        self.killed.push(p.pid);
        self.ok
    }
}
#[derive(Default)]
struct FakeClock {
    now: u64,
}
impl Clock for FakeClock {
    fn now_ms(&mut self) -> u64 {
        self.now
    }
    fn sleep_ms(&mut self, ms: u64) {
        self.now += ms;
    }
}

fn proc() -> ProcessResult {
    ProcessResult::new("process", 123, "user", vec!["file1".into()])
}

fn run(args: &[&str], script: Vec<Vec<ProcessResult>>, term_ok: bool) -> (CommandResult, Finder, Term, FakeClock) {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let mut f = Finder { script, ..Default::default() };
    let mut t = Term { ok: term_ok, ..Default::default() };
    let mut c = FakeClock::default();
    let r = run_command(&args, &mut f, &mut t, &mut c);
    (r, f, t, c)
}

#[test]
fn no_args_prints_usage_and_fails() {
    let (r, ..) = run(&[], vec![vec![]], true);
    assert_eq!((r.exit_code, r.command_name), (1, "help"));
    assert_eq!(r.output, CLI_USAGE);
}

#[test]
fn help_exits_zero_even_with_other_args() {
    let (r, f, ..) = run(&["a", "--help", "--timeout"], vec![vec![]], true);
    assert_eq!((r.exit_code, r.command_name), (0, "help"));
    assert_eq!(f.calls, 0);
}

#[test]
fn text_output() {
    let (r, f, ..) = run(&["file1", "file2"], vec![vec![proc()]], true);
    assert_eq!((r.exit_code, r.command_name), (0, "query"));
    assert_eq!(r.output, "PID\tUser\tProcess\n123\tuser\tprocess\n");
    assert_eq!(f.seen[0], ["file1", "file2"]);
}

#[test]
fn no_processes() {
    let (r, ..) = run(&["x"], vec![vec![]], true);
    assert_eq!(r.output, CLI_NO_PROCESSES);
    assert_eq!(r.exit_code, 0);
}

#[test]
fn json_output_ends_with_newline() {
    let (r, ..) = run(&["file1", "--json"], vec![vec![proc()]], true);
    assert_eq!(r.command_name, "query-json");
    assert_eq!(
        r.output,
        "{\"processes\":[{\"pid\":123,\"name\":\"process\",\"user\":\"user\",\"files\":[\"file1\"]}]}\n"
    );
}

#[test]
fn kill_reports_and_rescans() {
    let (r, f, t, _) = run(&["file1", "--kill"], vec![vec![proc()], vec![]], true);
    assert_eq!((r.exit_code, r.command_name), (0, "kill"));
    assert_eq!(t.killed, [123]);
    assert_eq!(f.calls, 2);
    assert_eq!(r.output, format!("Terminated process 123 (process)\n{CLI_NO_PROCESSES}"));
}

#[test]
fn kill_failure_still_exit_zero() {
    let (r, ..) = run(&["file1", "--kill"], vec![vec![proc()]], false);
    assert_eq!(r.exit_code, 0);
    assert!(r.output.starts_with("Failed to terminate process 123 (process)\n"));
}

#[test]
fn kill_with_json_orders_kill_lines_before_json() {
    let (r, ..) = run(&["--kill", "--json", "f"], vec![vec![proc()], vec![]], true);
    assert_eq!(r.output, "Terminated process 123 (process)\n{\"processes\":[]}\n");
}

#[test]
fn wait_unlocked_immediately() {
    let (r, f, _, c) = run(&["f", "--wait"], vec![vec![]], true);
    assert_eq!((r.exit_code, r.command_name), (0, "query-wait"));
    assert_eq!(r.output, format!("{CLI_WAITING}{CLI_UNLOCKED}"));
    assert_eq!((f.calls, c.now), (1, 0));
}

#[test]
fn wait_polls_every_200ms_until_unlocked() {
    let (r, f, _, c) = run(&["f", "--wait"], vec![vec![proc()], vec![proc()], vec![]], true);
    assert_eq!(r.exit_code, 0);
    assert_eq!((f.calls, c.now), (3, 400));
}

#[test]
fn wait_timeout_fails_with_exit_one() {
    let (r, _, _, c) = run(&["f", "--wait", "--timeout", "100"], vec![vec![proc()]], true);
    assert_eq!((r.exit_code, r.command_name), (1, "query-wait"));
    assert_eq!(r.output, format!("{CLI_WAITING}{CLI_TIMEOUT}"));
    // First poll at t=0 (not > 100), sleep to 200, second poll exceeds.
    assert_eq!(c.now, 200);
}

#[test]
fn wait_timeout_zero_checks_elapsed_strictly() {
    let (r, _, _, c) = run(&["f", "--wait", "--timeout", "0"], vec![vec![proc()]], true);
    assert_eq!(r.exit_code, 1);
    assert_eq!(c.now, 200);
}

#[test]
fn wait_with_json_warns_and_ignores_json() {
    let (r, ..) = run(&["f", "--wait", "--json"], vec![vec![]], true);
    assert_eq!(r.output, format!("{CLI_WARN_JSON_WAIT}{CLI_WAITING}{CLI_UNLOCKED}"));
}

#[test]
fn wait_ignores_kill() {
    let (_, _, t, _) = run(&["f", "--wait", "--kill"], vec![vec![]], true);
    assert!(t.killed.is_empty());
}

#[test]
fn timeout_errors() {
    let (r, ..) = run(&["f", "--timeout"], vec![vec![]], true);
    assert_eq!((r.exit_code, r.command_name, r.output.as_str()), (1, "query-wait", CLI_ERROR_TIMEOUT_ARG));
    let (r, ..) = run(&["f", "--timeout", "abc"], vec![vec![]], true);
    assert_eq!((r.exit_code, r.output.as_str()), (1, CLI_ERROR_INVALID_TIMEOUT));
    let (r, ..) = run(&["f", "--timeout", "99999999999"], vec![vec![]], true);
    assert_eq!(r.output, CLI_ERROR_INVALID_TIMEOUT);
}

#[test]
fn timeout_value_is_consumed_not_treated_as_path() {
    let (_, f, ..) = run(&["f", "--timeout", "5", "g"], vec![vec![]], true);
    assert_eq!(f.seen[0], ["f", "g"]);
}

#[test]
fn no_paths() {
    let (r, ..) = run(&["--json"], vec![vec![]], true);
    assert_eq!((r.exit_code, r.command_name, r.output.as_str()), (1, "query", CLI_ERROR_NO_PATHS));
}

#[test]
fn unknown_flags_are_paths() {
    let (_, f, ..) = run(&["--foo"], vec![vec![]], true);
    assert_eq!(f.seen[0], ["--foo"]);
}

#[test]
fn negative_timeout_means_forever() {
    // -5 => no timeout; becomes unlocked after 3 polls.
    let (r, f, ..) = run(&["f", "--wait", "--timeout", "-5"], vec![vec![proc()], vec![proc()], vec![]], true);
    assert_eq!((r.exit_code, f.calls), (0, 3));
}

#[test]
fn stoi_semantics() {
    assert_eq!(parse_stoi("100"), Some(100));
    assert_eq!(parse_stoi("  42abc"), Some(42));
    assert_eq!(parse_stoi("+7"), Some(7));
    assert_eq!(parse_stoi("-1"), Some(-1));
    assert_eq!(parse_stoi("abc"), None);
    assert_eq!(parse_stoi(""), None);
    assert_eq!(parse_stoi("-"), None);
    assert_eq!(parse_stoi("2147483647"), Some(i32::MAX));
    assert_eq!(parse_stoi("2147483648"), None);
    assert_eq!(parse_stoi("-2147483648"), Some(i32::MIN));
}
