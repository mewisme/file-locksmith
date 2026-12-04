//! Presentation helpers shared by the UI (and tested without a window).

use crate::model::ProcessResult;

fn is_sep(c: char) -> bool {
    c == '\\' || c == '/'
}

/// Length of the root of `p` (`C:\`, `C:`, `\\server\share\`, `\`), like `Path.GetPathRoot`.
fn root_len(p: &str) -> usize {
    let b: Vec<char> = p.chars().collect();
    let n = b.len();
    if n >= 2 && b[1] == ':' && b[0].is_ascii_alphabetic() {
        return if n >= 3 && is_sep(b[2]) { 3 } else { 2 };
    }
    if n >= 2 && is_sep(b[0]) && is_sep(b[1]) {
        // UNC: \\server\share[\]
        let mut seps = 0;
        for (i, c) in b.iter().enumerate().skip(2) {
            if is_sep(*c) {
                seps += 1;
                if seps == 2 {
                    return i + 1;
                }
            }
        }
        return n;
    }
    if n >= 1 && is_sep(b[0]) {
        return 1;
    }
    0
}

/// `Path.GetFileName`: the part after the last separator (or volume separator).
fn file_name(p: &str) -> &str {
    match p.rfind(|c| is_sep(c) || c == ':') {
        Some(i) => &p[i + 1..],
        None => p,
    }
}

/// `Path.GetDirectoryName`: `None` for a root or empty path.
fn directory_name(p: &str) -> Option<&str> {
    let root = root_len(p); // roots are ASCII: bytes == chars
    if p.len() <= root {
        return None;
    }
    match p.rfind(is_sep) {
        Some(i) if i >= root => Some(&p[..i]),
        _ => Some(&p[..root]),
    }
}

/// Text of the button in the top-left corner, `FileListToDescriptionConverter`:
/// the first path's file name (falling back to its directory, then its root) and `; +N` for N
/// additional paths.
pub fn describe_paths(paths: &[String]) -> String {
    let Some(first) = paths.first() else { return String::new() };
    let mut name = file_name(first).to_string();
    if name.is_empty() {
        name = directory_name(first).unwrap_or("").to_string();
    }
    if name.is_empty() {
        name = first[..root_len(first)].to_string();
    }
    if paths.len() == 1 { name } else { format!("{name}; +{}", paths.len() - 1) }
}

/// `UserToSystemWarningVisibilityConverter`: whether the "system user" warning icon shows.
pub fn is_system_user(user: &str) -> bool {
    let u = user.trim().to_uppercase();
    u == "SYSTEM" || u == "LOCALSYSTEM"
}

/// One path per line, the text of the "Selected file paths" dialog.
pub fn paths_text(paths: &[String]) -> String {
    paths.join("\n")
}

/// The text of the per-process "Files" dialog (`Environment.NewLine` = CRLF on Windows).
pub fn files_text(p: &ProcessResult) -> String {
    p.files.join("\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(p: &[&str]) -> String {
        describe_paths(&p.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn file_and_extra_count() {
        assert_eq!(d(&[r"C:\a\b.txt"]), "b.txt");
        assert_eq!(d(&[r"C:\a\b.txt", r"C:\c"]), "b.txt; +1");
        assert_eq!(d(&["a", "b", "c"]), "a; +2");
        assert_eq!(d(&[]), "");
    }

    #[test]
    fn directories_and_roots() {
        // GetFileName("C:\dir\") is empty -> GetDirectoryName gives "C:\dir"
        assert_eq!(d(&[r"C:\dir\"]), r"C:\dir");
        // roots fall back to GetPathRoot
        assert_eq!(d(&[r"C:\"]), r"C:\");
        assert_eq!(d(&[r"D:\x\y\"]), r"D:\x\y");
        assert_eq!(d(&[r"\\server\share\"]), r"\\server\share\");
    }

    #[test]
    fn system_user() {
        assert!(is_system_user("SYSTEM"));
        assert!(is_system_user(" localsystem "));
        assert!(is_system_user("System"));
        assert!(!is_system_user("alice"));
        assert!(!is_system_user("NT AUTHORITY\\SYSTEM"));
        assert!(!is_system_user(""));
    }

    #[test]
    fn dialog_texts() {
        assert_eq!(paths_text(&["a".into(), "b".into()]), "a\nb");
        let p = ProcessResult::new("x", 1, "u", vec!["f1".into(), "f2".into()]);
        assert_eq!(files_text(&p), "f1\r\nf2");
    }
}
