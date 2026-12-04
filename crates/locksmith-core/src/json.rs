//! JSON output of the CLI, byte-compatible with the original (`Windows.Data.Json`
//! `Stringify`): compact, keys in insertion order (`pid`, `name`, `user`, `files`).

use crate::model::ProcessResult;

fn push_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// `{"processes":[{"pid":1,"name":"a","user":"u","files":["f"]}]}` (no trailing newline).
pub fn processes_to_json(results: &[ProcessResult]) -> String {
    let mut out = String::from("{\"processes\":[");
    for (i, p) in results.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"pid\":");
        out.push_str(&p.pid.to_string());
        out.push_str(",\"name\":");
        push_string(&mut out, &p.name);
        out.push_str(",\"user\":");
        push_string(&mut out, &p.user);
        out.push_str(",\"files\":[");
        for (j, f) in p.files.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            push_string(&mut out, f);
        }
        out.push_str("]}");
    }
    out.push_str("]}");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty() {
        assert_eq!(processes_to_json(&[]), r#"{"processes":[]}"#);
    }

    #[test]
    fn matches_reference_capture() {
        // Output format captured from the installed PowerToys 0.102 FileLocksmithCLI.exe (values anonymized).
        let p = ProcessResult::new("powershell.exe", 27476, "alice", vec![r"D:\data\lockme.txt".into()]);
        assert_eq!(
            processes_to_json(&[p]),
            r#"{"processes":[{"pid":27476,"name":"powershell.exe","user":"alice","files":["D:\\data\\lockme.txt"]}]}"#
        );
    }

    #[test]
    fn escapes() {
        let p = ProcessResult::new("a\"b", 1, "u\n\u{1}", vec![]);
        assert_eq!(processes_to_json(&[p]), r#"{"processes":[{"pid":1,"name":"a\"b","user":"u\n\u0001","files":[]}]}"#);
    }
}
