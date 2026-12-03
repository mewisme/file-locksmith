//! Test probe: receives a request and writes the paths (one per line, UTF-8) to `--out <file>`.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| {
        std::env::current_exe()
            .map(|e| e.with_file_name("probe-out.txt").to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    #[cfg(windows)]
    {
        let text = match locksmith_ipc::parse_args(&args) {
            Ok(Some(src)) => match locksmith_ipc::receive(src) {
                Ok(r) => format!("OK\n{}", r.paths.join("\n")),
                Err(e) => format!("ERR {e}"),
            },
            Ok(None) => "NONE".to_string(),
            Err(e) => format!("ERR {e}"),
        };
        let _ = std::fs::write(out, text);
    }
    #[cfg(not(windows))]
    let _ = out;
}
