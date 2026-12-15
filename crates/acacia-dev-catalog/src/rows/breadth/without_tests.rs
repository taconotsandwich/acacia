//! The breadth rows the step runner's zero-test guard does not judge.

use std::path::Path;

use acacia_dev_support::cargo_target::CargoTestTarget;
use cargo_metadata::Metadata;

use crate::{
    cargo_inventory::{MacroLibraries, first_test, is_library_kind},
    rows::{Row, RowKind, RowsError},
};

/// Rows printed without a runner kind, so the step runner's zero-test guard
/// does not judge them. A package's own row, `breadth.<package>`, stays here
/// only while no target it runs holds a test ([`validate`]).
pub const ROWS_WITHOUT_TESTS: &[&str] = &[
    // The dependency-free audio plugin SDK defines no tests: acacia-bindgen's
    // audio_processor_abi checks its layouts against the C header, and
    // acacia-audio's processor tests register and load plugins through it.
    "breadth.acacia-audio-plugin-api",
    // Named GPU steps own every current test of the viewport target, so the
    // row skips them all. It still runs a test that no step owns.
    "breadth.acacia-editor-app.viewport",
    // Ownership and explicit breadth rows run the integration test target,
    // leaving only the empty crate root library target.
    "breadth.acacia-editor-integration",
    // The package only embeds editor assets and defines no tests.
    "breadth.acacia-package-editor-fixture",
    // These package editors only register a World View stage that adds
    // their package's plugin, and define no tests.
    "breadth.acacia-navigation2d-editor",
    "breadth.acacia-physics2d-editor",
    // Ownership splits integration tests into their own child step, leaving
    // only the empty crate root library target.
    "breadth.acacia-render-integration",
];

/// Refuse a listed row that no breadth row is, and a package's own row once
/// a target it runs holds a test, so the guard judges that row again. Any
/// other listed row is a target row whose tests named steps own, which the
/// ownership partition checks.
pub(super) fn validate(root: &Path, rows: &[Row]) -> Result<(), RowsError> {
    let metadata = acacia_dev_support::workspace_metadata(root)?;
    let libraries = MacroLibraries::from_metadata(&metadata);
    refuse_stale(ROWS_WITHOUT_TESTS, rows, |package, target| {
        let path = source(&metadata, package, target)?;
        first_test(path, &libraries).map_err(|error| error.to_string())
    })
    .map_err(RowsError::BreadthPolicy)
}

/// Every stale entry of `listed` among `rows`, in one error. `first_test`
/// names the first test a package's target holds.
pub(super) fn refuse_stale(
    listed: &[&str],
    rows: &[Row],
    mut first_test: impl FnMut(&str, &CargoTestTarget) -> Result<Option<String>, String>,
) -> Result<(), String> {
    let mut stale = Vec::new();
    for id in listed {
        let Some(row) = rows.iter().find(|row| row.id == *id) else {
            stale.push(format!("{id}: no breadth row has this id"));
            continue;
        };
        let RowKind::Libtest(libtest) = &row.kind else {
            stale.push(format!("{id}: the row runs no libtest suite"));
            continue;
        };
        for suite in &libtest.suites {
            if id.strip_prefix("breadth.") != Some(suite.package)
                || matches!(suite.target, CargoTestTarget::DocTests(_))
            {
                continue;
            }
            if let Some(test) = first_test(suite.package, &suite.target)? {
                stale.push(format!(
                    "{id}: {} defines the test `{test}` in {}",
                    suite.package,
                    describe(&suite.target)
                ));
            }
        }
    }
    if stale.is_empty() {
        return Ok(());
    }
    Err(format!(
        "ROWS_WITHOUT_TESTS (crates/acacia-dev-catalog/src/rows/breadth/without_tests.rs) keeps the zero-test \
         guard from rows it must judge; take each off the list:\n  {}",
        stale.join("\n  ")
    ))
}

fn source<'a>(metadata: &'a Metadata, package: &str, target: &CargoTestTarget) -> Result<&'a Path, String> {
    metadata
        .packages
        .iter()
        .find(|candidate| candidate.name.as_str() == package)
        .and_then(|package| {
            package.targets.iter().find(|candidate| match target {
                CargoTestTarget::Lib => candidate.kind.iter().any(is_library_kind),
                CargoTestTarget::Bin(name) => candidate.is_bin() && candidate.name == *name,
                CargoTestTarget::IntegrationTest(name) => candidate.is_test() && candidate.name == *name,
                CargoTestTarget::DocTests(_) => false,
            })
        })
        .map(|target| target.src_path.as_std_path())
        .ok_or_else(|| format!("Cargo metadata omits {package}'s {}", describe(target)))
}

fn describe(target: &CargoTestTarget) -> String {
    match target {
        CargoTestTarget::Lib => "library".to_owned(),
        CargoTestTarget::Bin(name) => format!("binary `{name}`"),
        CargoTestTarget::IntegrationTest(name) => format!("integration test `{name}`"),
        CargoTestTarget::DocTests(name) => format!("doctests of `{name}`"),
    }
}

#[cfg(test)]
#[path = "../../tests/rows/breadth/without_tests.rs"]
mod tests;
