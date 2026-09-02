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
//! Each budgeted crate is frozen at the exact count of its non-test sources,
//! and the comparison is an equality in both directions. A crate above its
//! budget has added unsafe code and fails. A crate below it has removed some
//! without lowering the table, which fails too, so a removal and its budget
//! land in one commit and the number only ever ratchets down. A budget that
//! reaches zero leaves `#![forbid(unsafe_code)]` as a formality.

use std::{
    cmp::Ordering,
    path::{Path, PathBuf},
};

const KEYWORD: &str = "unsafe";

// The `unsafe` line budget of each pinned crate, counted by `unsafe_lines` over
// `crate_non_test_sources`. Lowerable only; keep sorted by package.
const BUDGETS: &[(&str, usize)] = &[("acacia-ecs", 0), ("acacia-script-rs", 100)];

#[derive(Debug, Eq, PartialEq)]
enum Verdict {
    /// Crate sits exactly on its budget.
    Ok,
    /// Crate spells more unsafe lines than its budget allows.
    Added,
    /// Crate spells fewer; the budget must fall with the removal.
    Unratcheted,
}

pub(super) fn unsafe_budget(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just unsafe-budget".to_string());
    }
    let root = super::workspace_root()?;
    let report = measure_budgets(&root)?;
    let messages = violations(&report);
    if messages.is_empty() {
        for line in report_lines(&report) {
            println!("{line}");
        }
        return Ok(());
    }
    for message in &messages {
        eprintln!("{message}");
    }
    Err(format!("{} unsafe-budget violation(s)", messages.len()))
}

/// Every budgeted crate paired with its budget and the count measured under
/// `root`, in table order.
fn measure_budgets(root: &Path) -> Result<Vec<(&'static str, usize, usize)>, String> {
    let mut report = Vec::with_capacity(BUDGETS.len());
    for (package, budget) in BUDGETS {
        report.push((*package, *budget, measure(root, package)?));
    }
    Ok(report)
}

/// Lines of a crate's non-test sources that use the `unsafe` keyword.
fn measure(root: &Path, package: &str) -> Result<usize, String> {
    let sources = crate_non_test_sources(root, package)?;
    Ok(unsafe_line_counts(root, &sources)?
        .into_iter()
        .map(|(_, lines)| lines)
        .sum())
}

fn violations(report: &[(&str, usize, usize)]) -> Vec<String> {
    report
        .iter()
        .filter_map(|(package, budget, measured)| {
            verdict_message(package, *budget, *measured, verdict_for(*budget, *measured))
        })
        .collect()
}

fn verdict_for(budget: usize, measured: usize) -> Verdict {
    match measured.cmp(&budget) {
        Ordering::Equal => Verdict::Ok,
        Ordering::Greater => Verdict::Added,
        Ordering::Less => Verdict::Unratcheted,
    }
}

fn verdict_message(
    package: &str,
    budget: usize,
    measured: usize,
    verdict: Verdict,
) -> Option<String> {
    match verdict {
        Verdict::Ok => None,
        Verdict::Added => Some(format!(
            "{package}: {measured} unsafe line(s) exceed the budget of {budget}; the budget only \
             ratchets down, so drop the added unsafe code"
        )),
        Verdict::Unratcheted => Some(format!(
            "{package}: {measured} unsafe line(s) sit under the budget of {budget}; lower the \
             BUDGETS entry to {measured} in the same commit"
        )),
    }
}

fn report_lines(report: &[(&str, usize, usize)]) -> Vec<String> {
    report
        .iter()
        .map(|(package, budget, measured)| {
            format!("unsafe budget: {package} {budget}/{measured} (budget/measured)")
        })
        .collect()
}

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
#[cfg(test)]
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
