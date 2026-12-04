use super::*;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn idx(items: &[(&str, &str, PathKind)]) -> PathIndex {
    let mut i = PathIndex::new();
    for (k, d, kind) in items {
        i.insert(&w(k), d, *kind);
    }
    i
}

const V: &str = r"\Device\HarddiskVolume3";

fn p(rest: &str) -> String {
    format!("{V}{rest}")
}

#[test]
fn exact_file_returns_user_path() {
    let i = idx(&[(&p(r"\data\a.txt"), r"C:\data\a.txt", PathKind::File)]);
    assert_eq!(i.resolve(&w(&p(r"\data\a.txt"))).as_deref(), Some(r"C:\data\a.txt"));
    assert_eq!(i.resolve(&w(&p(r"\data\b.txt"))), None);
    assert_eq!(i.resolve(&w(&p(r"\data"))), None);
}

#[test]
fn file_is_not_a_prefix_container() {
    let i = idx(&[(&p(r"\data\a"), r"C:\data\a", PathKind::File)]);
    assert_eq!(i.resolve(&w(&p(r"\data\a\child"))), None);
    assert_eq!(i.resolve(&w(&p(r"\data\ab"))), None);
}

#[test]
fn directory_matches_descendants_only_at_boundaries() {
    let i = idx(&[(&p(r"\proj\src"), r"C:\proj\src", PathKind::Directory)]);
    assert_eq!(i.resolve(&w(&p(r"\proj\src"))).as_deref(), Some(r"C:\proj\src"));
    assert_eq!(i.resolve(&w(&p(r"\proj\src\main.rs"))).as_deref(), Some(r"C:\proj\src\main.rs"));
    assert_eq!(i.resolve(&w(&p(r"\proj\src\a\b\c.rs"))).as_deref(), Some(r"C:\proj\src\a\b\c.rs"));
    // string prefix but not a path-boundary prefix
    assert_eq!(i.resolve(&w(&p(r"\proj\src2\x"))), None);
    assert_eq!(i.resolve(&w(&p(r"\proj\srcfile"))), None);
    assert_eq!(i.resolve(&w(&p(r"\proj"))), None);
}

#[test]
fn comparison_is_case_insensitive_and_keeps_candidate_case_in_tail() {
    let i = idx(&[(&p(r"\Users\Alice"), r"C:\Users\Alice", PathKind::Directory)]);
    assert_eq!(i.resolve(&w(&p(r"\USERS\alice\Docs\ReadMe.TXT"))).as_deref(), Some(r"C:\Users\Alice\Docs\ReadMe.TXT"));
}

#[test]
fn unicode_names() {
    let i = idx(&[(&p(r"\данные"), r"C:\данные", PathKind::Directory)]);
    assert_eq!(i.resolve(&w(&p(r"\ДАННЫЕ\файл.txt"))).as_deref(), Some(r"C:\данные\файл.txt"));
    let j = idx(&[(&p(r"\😀"), r"C:\😀", PathKind::Directory)]);
    assert_eq!(j.resolve(&w(&p(r"\😀\x"))).as_deref(), Some(r"C:\😀\x"));
}

#[test]
fn drive_root_matches_below_but_not_the_volume_itself() {
    let key = format!("{V}\\");
    let i = idx(&[(&key, r"C:\", PathKind::Directory)]);
    assert_eq!(i.resolve(&w(&p(r"\Windows\notepad.exe"))).as_deref(), Some(r"C:\Windows\notepad.exe"));
    assert_eq!(i.resolve(&w(&key)).as_deref(), Some(r"C:\"));
    assert_eq!(i.resolve(&w(V)), None);
    assert_eq!(i.resolve(&w(r"\Device\HarddiskVolume33\x")), None);
}

#[test]
fn exact_beats_directory_and_shallow_directory_beats_deep() {
    let i = idx(&[
        (&p(r"\a"), r"C:\a", PathKind::Directory),
        (&p(r"\a\b"), r"D:\alias\b", PathKind::Directory),
        (&p(r"\a\b\f.txt"), r"E:\alias\f.txt", PathKind::File),
    ]);
    assert_eq!(i.resolve(&w(&p(r"\a\b\f.txt"))).as_deref(), Some(r"E:\alias\f.txt"));
    assert_eq!(i.resolve(&w(&p(r"\a\b\g.txt"))).as_deref(), Some(r"C:\a\b\g.txt"));
    assert_eq!(i.resolve(&w(&p(r"\a\b"))).as_deref(), Some(r"D:\alias\b"));
}

#[test]
fn duplicate_insert_replaces_display() {
    let i = idx(&[(&p(r"\a"), r"C:\a", PathKind::Directory), (&p(r"\A"), r"C:\A", PathKind::Directory)]);
    assert_eq!(i.len(), 1);
    assert_eq!(i.resolve(&w(&p(r"\a\x"))).as_deref(), Some(r"C:\A\x"));
}

#[test]
fn trailing_separator_candidate_below_directory() {
    let i = idx(&[(&p(r"\d"), r"C:\d", PathKind::Directory)]);
    assert_eq!(i.resolve(&w(&p(r"\d\"))).as_deref(), Some(r"C:\d\"));
}

#[test]
fn empty_index_and_garbage_candidates() {
    let i = PathIndex::new();
    assert_eq!(i.resolve(&w(&p(r"\a"))), None);
    let j = idx(&[(&p(r"\a"), r"C:\a", PathKind::Directory)]);
    assert_eq!(j.resolve(&[]), None);
    assert_eq!(j.resolve(&w(r"\")), None);
    assert_eq!(j.resolve(&w(r"\\\\")), None);
    assert_eq!(j.resolve(&w(r"\Device\NamedPipe\x")), None);
}

#[test]
fn many_directories_one_candidate() {
    let mut i = PathIndex::new();
    for n in 0..5000 {
        i.insert(&w(&p(&format!(r"\tree\d{n}"))), &format!(r"C:\tree\d{n}"), PathKind::Directory);
    }
    assert_eq!(i.resolve(&w(&p(r"\tree\d4999\x\y"))).as_deref(), Some(r"C:\tree\d4999\x\y"));
    assert_eq!(i.resolve(&w(&p(r"\tree\d5000\x"))), None);
}
