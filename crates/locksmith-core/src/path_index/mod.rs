//! Indexed matching of kernel (NT) file names against the user's query paths.
//!
//! The original implementation scanned a `std::map` of directories with a string prefix test for
//! every candidate handle (O(handles x directories)). This index instead hashes each
//! path-component prefix of the candidate once: cost is O(depth) hash probes per
//! candidate, with an early exit as soon as the prefix chain leaves every indexed path.
//!
//! Semantics preserved from the original:
//! * exact file / directory match returns the path as the user supplied it;
//! * a name *below* an indexed directory (at a `\` boundary - never a bare string prefix)
//!   returns `directory_path + remainder`;
//! * an exact match wins over a directory prefix, a shallower directory wins over a deeper one;
//! * a drive root such as `\Device\HarddiskVolume3\` matches only below it.
//!
//! Deliberate differences: comparison is case-insensitive (Windows file systems are, and
//! not every file system normalizes the case in a file object's name).

use std::collections::HashMap;

use crate::fold::fold_unit;

const SEP: u16 = b'\\' as u16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathKind {
    File,
    Directory,
}

struct Entry {
    /// Folded name without trailing separator.
    key: Box<[u16]>,
    /// The path as the caller wrote it.
    display: String,
    kind: PathKind,
    /// The kernel name ended with a backslash (drive roots).
    trailing: bool,
}

#[derive(Default)]
struct Node {
    /// Indices into `entries` whose folded key equals this prefix (usually 0 or 1).
    entries: Vec<u32>,
}

/// Result of a successful lookup.
#[derive(Debug, PartialEq, Eq)]
pub struct Match<'a> {
    /// The query path that matched.
    pub display: &'a str,
    /// For a match below a directory: the candidate's tail, to append to `display`.
    pub remainder: &'a [u16],
}

/// Reusable per-thread scratch space so lookups do not allocate.
#[derive(Default)]
pub struct Scratch {
    folded: Vec<u16>,
}

#[derive(Default)]
pub struct PathIndex {
    entries: Vec<Entry>,
    /// Hash of a folded prefix -> node. Contains every ancestor chain prefix of every
    /// entry (as a viable-prefix marker) and the entries themselves.
    nodes: HashMap<u64, Node, BuildHash>,
    max_components: usize,
}

#[derive(Default, Clone, Copy)]
struct BuildHash;
impl std::hash::BuildHasher for BuildHash {
    type Hasher = IdentityHasher;
    fn build_hasher(&self) -> IdentityHasher {
        IdentityHasher(0)
    }
}
/// The keys are already well-mixed 64-bit hashes.
struct IdentityHasher(u64);
impl std::hash::Hasher for IdentityHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!("only u64 keys are used")
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = v;
    }
}

#[inline]
fn mix(h: u64, u: u16) -> u64 {
    (h.rotate_left(5) ^ u as u64).wrapping_mul(0x517c_c1b7_2722_0a95)
}

#[inline]
fn finalize(h: u64) -> u64 {
    // Final avalanche so identity-hashed HashMap buckets spread well.
    let mut x = h;
    x ^= x >> 32;
    x = x.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x ^ (x >> 29)
}

fn strip_trailing(name: &[u16]) -> (&[u16], bool) {
    match name.split_last() {
        Some((&SEP, rest)) if !rest.is_empty() => (rest, true),
        _ => (name, false),
    }
}

impl PathIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Adds a query path, given as its kernel name (`\Device\HarddiskVolume3\dir\file`).
    ///
    /// Re-adding an identical (case-insensitive) kernel name replaces the earlier entry's
    /// display path, like the original `std::map` assignment.
    pub fn insert(&mut self, kernel_name: &[u16], display: &str, kind: PathKind) {
        let (raw_key, trailing) = strip_trailing(kernel_name);
        let key: Box<[u16]> = raw_key.iter().map(|&u| fold_unit(u)).collect();

        // Existing identical entry? Replace in place (also covers kind changes).
        let full_hash = {
            let mut h = 0u64;
            for &u in key.iter() {
                h = mix(h, u);
            }
            finalize(h)
        };
        if let Some(node) = self.nodes.get(&full_hash) {
            for &i in &node.entries {
                let e = &mut self.entries[i as usize];
                if e.key == key && e.trailing == trailing {
                    e.display = display.to_owned();
                    e.kind = kind;
                    return;
                }
            }
        }

        let idx = self.entries.len() as u32;
        let mut h = 0u64;
        let mut components = 0usize;
        for (i, &u) in key.iter().enumerate() {
            h = mix(h, u);
            let boundary = i + 1 == key.len() || key[i + 1] == SEP;
            if boundary && i > 0 {
                components += 1;
                self.nodes.entry(finalize(h)).or_default();
            }
        }
        // Ensure the single-unit key case still has a node.
        self.nodes.entry(full_hash).or_default().entries.push(idx);
        self.max_components = self.max_components.max(components.max(1));
        self.entries.push(Entry { key, display: display.to_owned(), kind, trailing });
    }

    /// Looks up a candidate kernel name. `scratch` is reused between calls.
    pub fn lookup<'a>(&'a self, candidate: &'a [u16], scratch: &mut Scratch) -> Option<Match<'a>> {
        if self.entries.is_empty() {
            return None;
        }
        let (name, has_trailing) = strip_trailing(candidate);
        let folded = &mut scratch.folded;
        folded.clear();

        let mut h = 0u64;
        let mut components = 0usize;
        let mut best_prefix: Option<Match<'a>> = None;
        let mut exact: Option<Match<'a>> = None;

        for (i, &u) in name.iter().enumerate() {
            let f = fold_unit(u);
            folded.push(f);
            h = mix(h, f);
            let end = i + 1;
            let at_boundary = end == name.len() || name.get(end) == Some(&SEP);
            if !at_boundary || i == 0 {
                continue;
            }
            components += 1;
            let Some(node) = self.nodes.get(&finalize(h)) else {
                // Left every indexed path chain: nothing can match.
                break;
            };
            let is_end = end == name.len();
            for &ei in &node.entries {
                let e = &self.entries[ei as usize];
                if *e.key != folded[..] {
                    continue; // hash collision
                }
                if is_end {
                    if e.trailing == has_trailing {
                        exact = Some(Match { display: &e.display, remainder: &[] });
                    } else if e.kind == PathKind::Directory && !e.trailing && has_trailing {
                        // "dir\" below "dir": remainder is the lone separator.
                        if best_prefix.is_none() {
                            best_prefix = Some(Match { display: &e.display, remainder: &candidate[name.len()..] });
                        }
                    }
                } else if e.kind == PathKind::Directory && best_prefix.is_none() {
                    let skip = if e.trailing { end + 1 } else { end };
                    best_prefix = Some(Match { display: &e.display, remainder: &name[skip.min(name.len())..] });
                }
            }
            if components >= self.max_components && !is_end {
                // No indexed chain is deeper than this; a prefix hit was already recorded.
                break;
            }
        }
        exact.or(best_prefix)
    }

    /// Convenience for tests and cold paths: allocates scratch and the joined string.
    pub fn resolve(&self, candidate: &[u16]) -> Option<String> {
        let mut s = Scratch::default();
        let m = self.lookup(candidate, &mut s)?;
        let mut out = String::with_capacity(m.display.len() + m.remainder.len());
        out.push_str(m.display);
        out.push_str(&String::from_utf16_lossy(m.remainder));
        Some(out)
    }
}

#[cfg(test)]
mod tests;
