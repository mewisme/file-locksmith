//! Test probe standing in for `file-locksmith-ui.exe`: writes the received paths next to itself.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = std::env::current_exe().map(|e| e.with_file_name("probe-out.txt")).unwrap_or_default();
    let text = match locksmith_ipc::parse_args(&args) {
        Ok(Some(src)) => match locksmith_ipc::receive(src) {
            Ok(r) => format!("OK\n{}", r.paths.join("\n")),
            Err(e) => format!("ERR {e}"),
        },
        other => format!("NOREQUEST {other:?}"),
    };
    let _ = std::fs::write(out, text);
}
