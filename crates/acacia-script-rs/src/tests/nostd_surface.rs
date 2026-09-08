//! The bare-target std-surface guard.
//!
//! `acacia-dev`'s `isolation.engine-no-std-aarch64-check` step builds this
//! crate for `aarch64-unknown-none` with `--no-default-features --features
//! acacia-script-rs/plugin`, which is the standing proof that the linkme
//! record slices link on bare metal. That step lives outside the unit suite
//! and only speaks once a std-only construct has already reached a production
//! module. This module pins the same invariant as a suite test: it walks this
//! crate's own `src/` tree and classifies every occurrence of the three
//! constructs a `no_std` build cannot carry - `thread_local!`, `std::sync`
//! and `catch_unwind`.
//!
//! An occurrence is accepted when it is one of:
//!
//! - **prose** - it sits in a comment, so it names the construct rather than
//!   using it. The one production example is the module doc of
//!   `ctx/commands.rs`, which explains that the command queue's thread-local
//!   lives in `acacia-scripting-core`.
//! - **test-only** - the file is under `src/tests/`. Every module that pulls a
//!   file out of that tree is `#[cfg(test)]`-gated, which
//!   [`test_sources_are_cfg_test_gated`] asserts separately, and a `cfg(test)`
//!   build is always a host build with `std`. Those files therefore never
//!   reach the bare target.
//! - **std-gated** - the occurrence, or an item it nests inside, carries a
//!   `#[cfg(feature = "std")]` attribute. The one production example is
//!   `lifecycle.rs`'s `DECLARED_TOGGLES` queue, whose `no_std` arm is an
//!   `acacia_core::__private::sync::Mutex` instead of a thread-local.
//!
//! Anything else fails with its `file:line`. The fix is the matching
//! `acacia_core::__private` equivalent (`sync::Mutex`, `sync::Once`,
//! `panic::catch_unwind`), never a `#[cfg(not(feature = "std"))]` stub - and a
//! line that reaches a construct through that `__private` path is accepted,
//! since it *is* the fix.
//!
//! The scan reads only the part of a line before its first `//`, so a
//! construct named in a trailing comment counts as prose too.

use std::fs;
use std::path::{Path, PathBuf};

/// The std-only constructs a `no_std` build of this crate cannot carry.
const NEEDLES: [&str; 3] = ["thread_local!", "std::sync", "catch_unwind"];

/// The prefix of the `no_std`-safe replacements in `acacia-core`. A line that
/// reaches one of the constructs through this path is already the fix.
const PRIVATE: &str = "__private::";

/// This crate's `src/` directory, as the test binary sees it.
fn src_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Every `.rs` file under `dir`, sorted so a failure lists in a stable order.
fn rust_sources(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        let entries =
            fs::read_dir(&next).unwrap_or_else(|err| panic!("read {}: {err}", next.display()));
        for entry in entries {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// `file` written relative to `root`, with forward slashes.
fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

/// The part of `line` the compiler sees: everything before its first `//`.
fn code(line: &str) -> &str {
    match line.find("//") {
        Some(at) => &line[..at],
        None => line,
    }
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Whether `haystack` contains `token` as a whole word.
fn contains_token(haystack: &str, token: &str) -> bool {
    let free = |c: Option<char>| !matches!(c, Some(c) if c.is_alphanumeric() || c == '_');
    haystack.match_indices(token).any(|(at, _)| {
        free(haystack[..at].chars().next_back())
            && free(haystack[at + token.len()..].chars().next())
    })
}

/// A `cfg` attribute that turns its item on only when `std` is enabled. The
/// `not(...)` arm is excluded: that gate carries the bare-target code.
fn is_std_gate(line: &str) -> bool {
    let line = line.trim_start();
    (line.starts_with("#[cfg") || line.starts_with("#![cfg"))
        && line.contains("feature = \"std\"")
        && !line.contains("not(feature = \"std\")")
}

/// A `cfg` attribute that turns its item on only in a test build.
fn is_test_gate(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("#[cfg") && contains_token(line, "test")
}

/// Whether the file's own leading inner attributes gate all of it on `std`.
fn file_is_std_gated(lines: &[&str]) -> bool {
    lines
        .iter()
        .take_while(|line| {
            let line = line.trim_start();
            line.is_empty() || line.starts_with("#!") || line.starts_with("//")
        })
        .any(|line| is_std_gate(line))
}

/// The contiguous run of attribute and comment lines directly above `at`.
fn attributes_above(lines: &[&str], at: usize) -> Vec<usize> {
    let mut block = Vec::new();
    for index in (0..at).rev() {
        let line = lines[index].trim_start();
        if line.starts_with('#') || line.starts_with("//") {
            block.push(index);
        } else {
            break;
        }
    }
    block
}

/// Whether the hit on line `at` is covered by a `#[cfg(feature = "std")]` on
/// its own item or on one of the items it nests inside. Each step walks out to
/// the nearest preceding line at a shallower indent - the opener of the
/// enclosing block - and inspects that opener's own attribute run.
fn is_std_gated(lines: &[&str], at: usize) -> bool {
    let mut cursor = at;
    loop {
        if attributes_above(lines, cursor)
            .into_iter()
            .any(|index| is_std_gate(lines[index]))
        {
            return true;
        }
        let depth = indent(lines[cursor]);
        if depth == 0 {
            return false;
        }
        match (0..cursor)
            .rev()
            .find(|&index| !lines[index].trim().is_empty() && indent(lines[index]) < depth)
        {
            Some(opener) => cursor = opener,
            None => return false,
        }
    }
}

/// The production `.rs` files of this crate, paired with their text: every
/// source under `src/` that is not part of the `cfg(test)`-only tree.
fn production_sources(root: &Path) -> Vec<(String, String)> {
    rust_sources(root)
        .into_iter()
        .filter_map(|file| {
            let rel = relative(root, &file);
            if rel.starts_with("tests/") {
                return None;
            }
            let text =
                fs::read_to_string(&file).unwrap_or_else(|err| panic!("read src/{rel}: {err}"));
            Some((rel, text))
        })
        .collect()
}

#[test]
fn production_std_constructs_are_gated() {
    let root = src_root();
    let sources = production_sources(&root);
    let mut leaks = Vec::new();

    for (rel, text) in &sources {
        let lines: Vec<&str> = text.lines().collect();
        if file_is_std_gated(&lines) {
            continue;
        }
        for (index, line) in lines.iter().enumerate() {
            let source = code(line);
            let Some(needle) = NEEDLES.iter().find(|needle| source.contains(**needle)) else {
                continue;
            };
            if source.contains(PRIVATE) || is_std_gated(&lines, index) {
                continue;
            }
            leaks.push(format!(
                "src/{rel}:{}: `{needle}` outside a std gate: {}",
                index + 1,
                line.trim()
            ));
        }
    }

    assert!(
        sources.len() > 10,
        "the scan found only {} production sources under src/, so it is not reading this crate",
        sources.len()
    );
    assert!(
        leaks.is_empty(),
        "std-only constructs reach the aarch64-unknown-none build of this crate; \
         use the acacia_core::__private equivalents instead:\n{}",
        leaks.join("\n")
    );
}

#[test]
fn test_sources_are_cfg_test_gated() {
    let root = src_root();
    let mut ungated = Vec::new();
    let mut declarations = 0usize;

    for (rel, text) in production_sources(&root) {
        let lines: Vec<&str> = text.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            let line = code(line);
            if !line.contains("#[path") || !line.contains("tests/") {
                continue;
            }
            declarations += 1;
            if attributes_above(&lines, index)
                .into_iter()
                .any(|above| is_test_gate(lines[above]))
            {
                continue;
            }
            ungated.push(format!("src/{rel}:{}: {}", index + 1, line.trim()));
        }
    }

    assert!(
        declarations > 10,
        "the scan found only {declarations} `#[path]` declarations into src/tests/"
    );
    assert!(
        ungated.is_empty(),
        "these modules pull src/tests/ source into a non-test build:\n{}",
        ungated.join("\n")
    );
}

#[test]
fn the_gate_classifier_reads_cfg_attributes() {
    let gated = [
        "#[cfg(feature = \"std\")]",
        "fn host_only() {",
        "    let _ = std::sync::atomic::AtomicUsize::new(0);",
        "}",
    ];
    assert!(is_std_gated(&gated, 2));

    let nested = [
        "#[cfg(feature = \"std\")]",
        "mod host {",
        "    fn queue() {",
        "        thread_local! { static Q: u8 = const { 0 }; }",
        "    }",
        "}",
    ];
    assert!(is_std_gated(&nested, 3));

    let bare = [
        "#[cfg(not(feature = \"std\"))]",
        "fn bare_only() {",
        "    let _ = std::sync::atomic::AtomicUsize::new(0);",
        "}",
    ];
    assert!(!is_std_gated(&bare, 2));

    let neighbour = [
        "#[cfg(feature = \"std\")]",
        "fn host_only() {}",
        "",
        "fn anywhere() {",
        "    let _ = catch_unwind(|| ());",
        "}",
    ];
    assert!(!is_std_gated(&neighbour, 4));

    assert!(is_test_gate("#[cfg(all(test, feature = \"std\"))]"));
    assert!(!is_test_gate("#[cfg(feature = \"latest\")]"));
    assert_eq!(
        code("    let _ = 1; // std::sync mention"),
        "    let _ = 1; "
    );
}
