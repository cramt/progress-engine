//! Every node name SEMANTICS.md shows in backticks names something in `src/`.
//!
//! b58 reshaped `PlaysLand` and left a row showing the old shape; b59's
//! overseer check found six more rows naming nodes that had been renamed or
//! removed. Reviewers only see trees, so a stale row reaches nobody but the
//! next writer, who reads it as the rule. This test is the ratchet: a new
//! stale name fails it, and `STALE` only shrinks.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Names SEMANTICS.md showed, with no match in `src/`, when this test was
/// added. Fix the row (to the node's current name, or the shape it has now)
/// and delete its entry here; the test fails if an entry is no longer stale.
const STALE: &[&str] = &[
    "CreateOfEach",
    "DiscardAtRandom",
    "ExtraTurnAfterThat",
    "InOpeningHand",
    "ReflexiveTrigger",
    "RevealFromOpeningHand",
];

fn rust_sources(dir: &Path, out: &mut String) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push_str(&std::fs::read_to_string(&path).unwrap());
            out.push('\n');
        }
    }
}

fn identifiers(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.char_indices()
        .filter(|&(i, c)| {
            (c.is_ascii_alphabetic() || c == '_')
                && text[..i]
                    .chars()
                    .next_back()
                    .is_none_or(|p| !(p.is_ascii_alphanumeric() || p == '_'))
        })
        .map(|(i, _)| {
            let len = text[i..]
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(text.len() - i);
            (i, &text[i..i + len])
        })
}

/// A node name as a row writes it: `PlaysLand`, or a single word before `::`.
fn is_node_name(code: &str, at: usize, word: &str) -> bool {
    let mut chars = word.chars();
    let first_upper = chars.next().is_some_and(|c| c.is_ascii_uppercase());
    let humps = word.chars().skip(1).any(|c| c.is_ascii_uppercase());
    let lower = word.chars().any(|c| c.is_ascii_lowercase());
    first_upper && lower && (humps || code[at + word.len()..].starts_with("::"))
}

#[test]
fn semantics_names_exist_in_src() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut src = String::new();
    rust_sources(&root.join("src"), &mut src);
    let known: BTreeSet<&str> = identifiers(&src).map(|(_, w)| w).collect();

    let semantics = std::fs::read_to_string(root.join("SEMANTICS.md")).unwrap();
    let mut missing: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (n, line) in semantics.lines().enumerate() {
        for code in line.split('`').skip(1).step_by(2) {
            for (at, word) in identifiers(code) {
                if is_node_name(code, at, word) && !known.contains(word) {
                    missing.entry(word).or_default().push(n + 1);
                }
            }
        }
    }

    let new: Vec<String> = missing
        .iter()
        .filter(|(w, _)| !STALE.contains(w))
        .map(|(w, lines)| format!("{w} (SEMANTICS.md lines {lines:?})"))
        .collect();
    let fixed: Vec<&str> = STALE
        .iter()
        .copied()
        .filter(|w| !missing.contains_key(w))
        .collect();
    assert!(
        new.is_empty(),
        "SEMANTICS.md names nodes that no longer exist in src/; rewrite each row to the node's current shape: {new:?}"
    );
    assert!(
        fixed.is_empty(),
        "no longer stale, delete from STALE in tests/semantics_names.rs: {fixed:?}"
    );
}
