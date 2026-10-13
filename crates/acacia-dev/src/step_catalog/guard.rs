//! The Cargo test target guard: every cargo test step runs what the workspace
//! has, every target no step runs is in the deferred-target ledger, every
//! test group of a target a step runs is run by some step, and the breadth
//! rows and the named steps split the packages between them.

use std::collections::{BTreeMap, BTreeSet};

use crate::cargo_inventory::CargoInventory;
use crate::cargo_selection::{command_selection, test_groups};
use crate::rows::{coverage_partition, EXCLUDED_PACKAGES, NAMED_STEP_PACKAGES};

use super::{
    cargo_test::{cargo_tests, CargoTest},
    omissions::{target_matches, validate_deferred_target_ledger, CoverageTarget},
    CatalogStep,
};

pub(crate) fn validate(inventory: &CargoInventory, steps: &[CatalogStep]) -> Result<(), String> {
    let errors = match cargo_tests(inventory, steps) {
        Ok(tests) => {
            let errors =
                validate_deferred_target_ledger(inventory, &covered_targets(inventory, &tests));
            if errors.is_empty() {
                [
                    group_coverage(inventory, &tests),
                    package_coverage(inventory, steps, &tests),
                ]
                .into_iter()
                .filter_map(Result::err)
                .collect()
            } else {
                errors
            }
        }
        Err(errors) => errors,
    };
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Cargo test target inventory mismatches:\n{}",
            errors.join("\n")
        ))
    }
}

/// Every test group of every integration target a test-bearing step
/// executes is run by one of them; the error lists the others as sorted
/// `package test:target module m (predicate)` labels, followed by
/// ` tests (gate)` for tests with a gate of their own, or `package
/// test:target tests (gate)` for those outside the gated modules. It is
/// checked once the ledger check passes, when the targets no step executes
/// are exactly the deferred ones, so a deferred target is exempt.
fn group_coverage(
    inventory: &CargoInventory,
    tests: &BTreeMap<&str, CargoTest>,
) -> Result<(), String> {
    let reached = tests
        .values()
        .flat_map(|test| {
            test.test_groups
                .iter()
                .map(move |(target, module, gate)| (&test.package, target, module, gate))
        })
        .collect::<BTreeSet<_>>();
    let mut unreached = BTreeSet::new();
    for test in tests.values() {
        for target in &inventory.packages[&test.package].targets {
            if !test
                .targets
                .iter()
                .any(|executed| target_matches(executed, target))
            {
                continue;
            }
            for group in test_groups(target) {
                let (module, gate) = group.key();
                if reached.contains(&(&test.package, &target.name, &module, &gate)) {
                    continue;
                }
                let module = group
                    .module
                    .map(|(name, module)| {
                        format!(" module {name} ({})", module.predicate.canonical())
                    })
                    .unwrap_or_default();
                let gate = gate
                    .map(|gate| format!(" tests ({gate})"))
                    .unwrap_or_default();
                unreached.insert(format!(
                    "{} test:{}{module}{gate}",
                    test.package, target.name
                ));
            }
        }
    }
    if unreached.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "feature-gated tests that no test-bearing cargo test step reaches: {:?}",
            unreached.into_iter().collect::<Vec<_>>()
        ))
    }
}

pub(super) fn covered_targets(
    inventory: &CargoInventory,
    tests: &BTreeMap<&str, CargoTest>,
) -> BTreeSet<CoverageTarget> {
    tests
        .values()
        .flat_map(|test| {
            let package = &inventory.packages[&test.package];
            test.targets
                .iter()
                .map(move |target| CoverageTarget::executed(&test.package, package, target.clone()))
        })
        .collect()
}

fn package_coverage(
    inventory: &CargoInventory,
    steps: &[CatalogStep],
    tests: &BTreeMap<&str, CargoTest>,
) -> Result<(), String> {
    let (breadth, named) = coverage_partition(inventory, NAMED_STEP_PACKAGES, EXCLUDED_PACKAGES)?;
    validate_named_step_execution(&named, &named_step_packages(tests))?;
    validate_breadth_steps(&breadth, &breadth_steps(steps, tests))
}

/// What the breadth check reads of each `breadth.` step.
pub(super) fn breadth_steps<'a>(
    steps: &'a [CatalogStep],
    tests: &BTreeMap<&str, CargoTest>,
) -> Vec<BreadthStep<'a>> {
    steps
        .iter()
        .filter(|step| step.id.starts_with("breadth."))
        .map(|step| BreadthStep {
            id: &step.id,
            mac_scoped: step.required_environment() == "macos-aarch64",
            libtest: tests.get(step.id.as_str()).is_some_and(|test| !test.custom),
            packages: command_selection(&step.args()).map(|selection| {
                selection
                    .cargo
                    .packages
                    .iter()
                    .map(|package| (*package).to_owned())
                    .collect()
            }),
        })
        .collect()
}

/// The packages the test-bearing cargo test steps outside the breadth rows
/// execute.
pub(super) fn named_step_packages(tests: &BTreeMap<&str, CargoTest>) -> BTreeSet<String> {
    tests
        .iter()
        .filter(|(id, _)| !id.starts_with("breadth."))
        .map(|(_, test)| test.package.clone())
        .collect()
}

fn validate_named_step_execution(
    named: &BTreeSet<String>,
    executed: &BTreeSet<String>,
) -> Result<(), String> {
    let unproven = named.difference(executed).cloned().collect::<Vec<_>>();
    if !unproven.is_empty() {
        return Err(format!(
            "named-step coverage list claims packages that no named non-breadth cargo test step executes: {unproven:?}"
        ));
    }
    Ok(())
}

/// What the breadth check reads of a `breadth.` step.
pub(super) struct BreadthStep<'a> {
    id: &'a str,
    /// Whether it runs only on Apple Silicon macOS.
    mac_scoped: bool,
    /// Whether it runs libtest suites.
    libtest: bool,
    /// The packages its Cargo selection names, or why it cannot be parsed.
    packages: Result<Vec<String>, String>,
}

/// Every breadth step runs one breadth package's libtest suites on Apple
/// Silicon macOS, and every breadth package has one.
fn validate_breadth_steps(
    breadth_packages: &BTreeSet<String>,
    steps: &[BreadthStep<'_>],
) -> Result<(), String> {
    let active = active_breadth_packages(breadth_packages, steps)?;
    let missing = breadth_packages
        .difference(&active)
        .cloned()
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        return Err(format!(
            "generated breadth steps do not execute every breadth package; missing={missing:?}"
        ));
    }
    Ok(())
}

pub(super) fn active_breadth_packages(
    breadth_packages: &BTreeSet<String>,
    steps: &[BreadthStep<'_>],
) -> Result<BTreeSet<String>, String> {
    let mut active = BTreeSet::new();
    for step in steps {
        let id = step.id;
        if !step.mac_scoped {
            return Err(format!(
                "breadth step `{id}` must be scoped to Apple Silicon macOS"
            ));
        }
        if !step.libtest {
            return Err(format!(
                "breadth step `{id}` must use existing exact libtest evidence"
            ));
        }
        let packages = step
            .packages
            .as_ref()
            .map_err(|error| format!("breadth step `{id}`: {error}"))?;
        let [package] = packages.as_slice() else {
            return Err(format!(
                "breadth step `{id}` must select one exact Cargo package, found {:?}",
                packages.iter().collect::<BTreeSet<_>>()
            ));
        };
        if !breadth_packages.contains(package) {
            return Err(format!(
                "breadth step `{id}` selects `{package}`, which is not a breadth package"
            ));
        }
        let prefix = format!("breadth.{package}");
        if id != prefix && !id.starts_with(&format!("{prefix}.")) {
            return Err(format!(
                "breadth step `{id}` must use `{prefix}` or `{prefix}.<label>` for package `{package}`"
            ));
        }
        active.insert(package.clone());
    }
    Ok(active)
}

#[cfg(test)]
#[path = "../tests/step_catalog/guard/mod.rs"]
mod tests;
