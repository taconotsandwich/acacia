//! Per-crate `unsafe` keyword budget for the git-visible Rust workspace.
//!
//! The measurement counts lines, not tokens: a line that spells `unsafe`
//! several times counts once, and an identifier that merely contains the
//! letters never counts, so `#![forbid(unsafe_code)]` reads as zero. The scan
//! is lexical rather than syntactic, so a comment or a string literal that
//! spells the keyword counts too; over-counting keeps the rule short enough to
//! hold in the head and lets no real `unsafe` block slip past.
//!
//! `acacia-ecs` is pinned at zero. Its crate root opens with
//! `#![forbid(unsafe_code)]`, and the tests below hold that line and the count
//! it implies in place, so no later change can quietly introduce unsafe code
//! into the ECS.
//!
//! Only the tests read these helpers today, so the module is compiled for
//! tests alone.

#![cfg(test)]

use std::path::{Path, PathBuf};

const KEYWORD: &str = "unsafe";

/// Number of lines in `contents` that use the `unsafe` keyword.
fn unsafe_lines(contents: &str) -> usize {
    contents.lines().filter(|line| uses_keyword(line)).count()
}

/// The files among `files` that use the `unsafe` keyword, each paired with its
/// number of using lines. Paths stay relative to `root`, and a file without a
/// single use is left out.
fn unsafe_line_counts(root: &Path, files: &[PathBuf]) -> Result<Vec<(PathBuf, usize)>, String> {
    let mut counts = Vec::new();
    for relative in files {
        let path = root.join(relative);
        let contents = std::fs::read_to_string(&path)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        let lines = unsafe_lines(&contents);
        if lines > 0 {
            counts.push((relative.clone(), lines));
        }
    }
    Ok(counts)
}

fn uses_keyword(line: &str) -> bool {
    line.match_indices(KEYWORD).any(|(start, _)| {
        !is_word_char(line[..start].chars().next_back())
            && !is_word_char(line[start + KEYWORD.len()..].chars().next())
    })
}

fn is_word_char(character: Option<char>) -> bool {
    character.is_some_and(|character| character.is_alphanumeric() || character == '_')
}

/// Every tracked `.rs` file of a crate, its test and bench sources included.
fn crate_rust_sources(root: &Path, package: &str) -> Result<Vec<PathBuf>, String> {
    tracked_rust_files(root, &format!("crates/{package}/*.rs"))
}

// A crate's non-test sources are its tracked `.rs` files under
// `crates/<package>/src` other than those inside a `tests` directory or named
// `tests.rs` or `*_tests.rs`.
fn crate_non_test_sources(root: &Path, package: &str) -> Result<Vec<PathBuf>, String> {
    let sources = tracked_rust_files(root, &format!("crates/{package}/src/*.rs"))?;
    Ok(sources
        .into_iter()
        .filter(|relative| !is_test_source(relative))
        .collect())
}

fn is_test_source(relative: &Path) -> bool {
    if relative
        .components()
        .any(|component| component.as_os_str() == "tests")
    {
        return true;
    }
    relative
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "tests.rs" || name.ends_with("_tests.rs"))
}

fn tracked_rust_files(root: &Path, pathspec: &str) -> Result<Vec<PathBuf>, String> {
    let files = crate::git_source_files::enumerate(
        root,
        [pathspec],
        "list crate Rust sources",
        "git returned a non-UTF-8 workspace path",
        |command| command.output(),
        |relative| {
            let relative = PathBuf::from(relative);
            (root.join(&relative).is_file()
                && relative
                    .extension()
                    .is_some_and(|extension| extension == "rs"))
            .then_some(relative)
        },
    )?;
    Ok(files.into_iter().collect())
}

#[cfg(test)]
#[path = "tests/unsafe_budget/mod.rs"]
mod tests;
