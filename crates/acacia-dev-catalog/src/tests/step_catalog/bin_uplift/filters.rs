//! Which tests a libtest run starts: its filters, skips and ignored flags,
//! applied to each test's name the way libtest names and matches it.

use super::source::Ignored;
use crate::cargo_selection::CommandSelection;

/// The name libtest gives a test function: its module path inside the
/// target, then its own name.
pub(super) fn test_name(module: &[String], name: &str) -> String {
    module
        .iter()
        .map(String::as_str)
        .chain([name])
        .collect::<Vec<_>>()
        .join("::")
}

/// Whether libtest, run with `selection`'s arguments, may run the test
/// `name`: a filter matches it, or there is none; no skip matches it; and
/// `--ignored` or `--include-ignored` agrees with its `#[ignore]`. A filter
/// or skip matches a name it is part of, or with `--exact` the whole name.
pub(super) fn selects(selection: &CommandSelection<'_>, name: &str, ignored: Ignored) -> bool {
    let matches = |pattern: &&str| {
        if selection.exact {
            name == *pattern
        } else {
            name.contains(pattern)
        }
    };
    let filtered = selection.filters.is_empty() || selection.filters.iter().any(matches);
    let skipped = selection.skips.iter().any(matches);
    let wanted = selection.include_ignored
        || match ignored {
            Ignored::Never => !selection.ignored_only,
            Ignored::Always => selection.ignored_only,
            Ignored::Sometimes => true,
        };
    filtered && !skipped && wanted
}
