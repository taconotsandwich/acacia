use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use acacia_dev_support::cargo_target::CargoTestTarget;

use crate::{
    cargo_inventory::{CargoInventory, InventoryKind, InventoryTarget, MacroLibraries, possibly_contains_test},
    cargo_selection::{CommandSelection, ExecutingTarget, command_selection, enabled_features, runs_test},
    gpu_sources::SourceTest,
    rows::{Host, Row, RowKind, RowsError},
    source_modules::ModuleTree,
    step_catalog::{CatalogStep, cargo_tests},
};

use super::leak;

#[path = "selection.rs"]
mod selection;

type Case = (String, ExecutingTarget, String);

/// Keep the original targets, doctests and uncovered CPU tests. Only a
/// registered GPU name that another owner runs everywhere the row runs
/// receives an exact skip.
pub(super) fn partition(
    root: &Path,
    inventory: &CargoInventory,
    tree: &ModuleTree,
    named: &[CatalogStep],
    rows: Vec<Row>,
) -> Result<Vec<Row>, RowsError> {
    let sources = crate::gpu_sources::tests(root, inventory, tree)?;
    let packages = sources
        .iter()
        .map(|source| source.package.as_str())
        .collect::<BTreeSet<_>>();
    let named = named
        .iter()
        .filter(|step| {
            step.program() == "cargo"
                && command_selection(&step.args()).is_ok_and(|selection| {
                    selection
                        .cargo
                        .packages
                        .iter()
                        .any(|package| packages.contains(package))
                })
        })
        .cloned()
        .collect::<Vec<_>>();
    let mut owned = named_ownership(inventory, &named, &sources)?;
    let metadata = acacia_dev_support::workspace_metadata(root)?;
    let libraries = MacroLibraries::from_metadata(&metadata);
    let mut result = Vec::new();
    for mut row in rows {
        let RowKind::Libtest(libtest) = &row.kind else {
            result.push(row);
            continue;
        };
        let selection = command_selection(&row.args)?;
        let package = libtest
            .suites
            .first()
            .ok_or_else(|| RowsError::BreadthPolicy("breadth row has no suites".to_owned()))?
            .package;
        let enabled = enabled_features(package, &inventory.packages[package], &selection.cargo)?;
        let mut exclusions = BTreeMap::<ExecutingTarget, BTreeSet<String>>::new();
        let mut claims = BTreeSet::new();
        for source in sources.iter().filter(|source| source.package == package) {
            if libtest
                .suites
                .iter()
                .any(|suite| identity(suite.target) == source.target)
                && runs_test(&selection, &enabled, &source.test)
            {
                let key = case(source);
                if owned
                    .get(&key)
                    .is_some_and(|owners| covered(owners, row.host, source.host))
                {
                    exclusions
                        .entry(source.target.clone())
                        .or_default()
                        .insert(source.test.name.clone());
                } else {
                    claims.insert(key);
                }
            }
        }
        // A GPU test gives the host's adapter's result.
        if !claims.is_empty() {
            row.host = match row.host {
                Host::Any => Host::PerHost,
                Host::AnyDevOnlyHost => Host::DevOnlyHost,
                host => host,
            };
            row.tiers = super::labels::tiers(row.host);
        }
        for key in claims {
            owned.entry(key).or_default().insert(row.host.name());
        }
        if exclusions.is_empty() {
            result.push(row);
            continue;
        }
        let names = exclusions.values().flatten().cloned().collect::<BTreeSet<_>>();
        for suite in &libtest.suites {
            let target = identity(suite.target);
            // Rustdoc labels contain a source location, rather than a Rust
            // identifier path, and cannot equal these exact function names.
            if matches!(target, ExecutingTarget::DocTests(_)) {
                continue;
            }
            let built = inventory.packages[package]
                .targets
                .iter()
                .find(|built| crate::cargo_selection::target_identity(built).as_ref() == Some(&target))
                .ok_or_else(|| {
                    RowsError::BreadthPolicy(format!("breadth target {target:?} is absent from {package}"))
                })?;
            for name in &names {
                if exclusions.get(&target).is_some_and(|excluded| excluded.contains(name)) {
                    continue;
                }
                let possible = if built.kind == InventoryKind::IntegrationTest {
                    integration_runs(built, &selection, &enabled, name)
                } else {
                    let package_metadata = metadata
                        .packages
                        .iter()
                        .find(|candidate| candidate.name.as_str() == package)
                        .ok_or_else(|| {
                            RowsError::BreadthPolicy(format!("Cargo metadata omits breadth package {package}"))
                        })?;
                    let source = package_metadata
                        .targets
                        .iter()
                        .find(|candidate| {
                            candidate.name == built.name
                                && candidate
                                    .kind
                                    .iter()
                                    .map(ToString::to_string)
                                    .collect::<BTreeSet<_>>()
                                    .into_iter()
                                    .collect::<Vec<_>>()
                                    .join("+")
                                    == built.target_kind
                        })
                        .ok_or_else(|| {
                            RowsError::BreadthPolicy(format!(
                                "Cargo metadata omits breadth target {package}/{target:?}"
                            ))
                        })?;
                    possibly_contains_test(source.src_path.as_std_path(), name, &libraries)?
                };
                if possible {
                    return Err(RowsError::BreadthPolicy(format!(
                        "{}: exact GPU exclusion {name} could remove an uncovered case in {target:?}",
                        row.id
                    )));
                }
            }
        }
        result.extend(selection::bounded(row, inventory, &exclusions, &names).map_err(RowsError::BreadthPolicy)?);
    }
    Ok(result)
}

/// The hosts that run GPU tests: a hardware adapter is a development host's.
const GPU_HOSTS: [Host; 2] = [Host::LinuxX86_64, Host::MacOsAarch64];

/// Whether owners on these hosts run a GPU test on every GPU host where both
/// a row on `row` and the test's `source` run.
fn covered(owners: &BTreeSet<&str>, row: Host, source: &str) -> bool {
    GPU_HOSTS
        .iter()
        .filter(|host| host.admits(row.name()) && host.admits(source))
        .all(|host| owners.iter().any(|owner| host.admits(owner)))
}

fn case(source: &SourceTest) -> Case {
    (source.package.clone(), source.target.clone(), source.test.name.clone())
}

/// Each GPU case a named step runs, with the hosts of the steps that run it.
fn named_ownership<'a>(
    inventory: &CargoInventory,
    named: &'a [CatalogStep],
    sources: &[SourceTest],
) -> Result<BTreeMap<Case, BTreeSet<&'a str>>, RowsError> {
    let runs = cargo_tests(inventory, named).map_err(|errors| RowsError::BreadthPolicy(errors.join("\n")))?;
    let mut owned = BTreeMap::<Case, BTreeSet<&str>>::new();
    for step in named {
        let Some(run) = runs.get(step.id.as_str()).filter(|run| !run.custom) else {
            continue;
        };
        let args = step.args();
        let selection = command_selection(&args)?;
        let enabled = enabled_features(&run.package, &inventory.packages[&run.package], &selection.cargo)?;
        for source in sources
            .iter()
            .filter(|source| source.package == run.package && run.targets.contains(&source.target))
        {
            if runs_test(&selection, &enabled, &source.test) {
                owned.entry(case(source)).or_default().insert(&step.host);
            }
        }
    }
    Ok(owned)
}

fn identity(target: CargoTestTarget) -> ExecutingTarget {
    match target {
        CargoTestTarget::Lib => ExecutingTarget::Library,
        CargoTestTarget::Bin(name) => ExecutingTarget::Binary(name.to_owned()),
        CargoTestTarget::IntegrationTest(name) => ExecutingTarget::IntegrationTest(name.to_owned()),
        CargoTestTarget::DocTests(name) => ExecutingTarget::DocTests(name.to_owned()),
    }
}

fn integration_runs(
    target: &InventoryTarget,
    selection: &CommandSelection<'_>,
    enabled: &BTreeSet<String>,
    name: &str,
) -> bool {
    target
        .ungated_tests
        .iter()
        .chain(
            target
                .module_feature_gates
                .values()
                .filter(|module| module.predicate.matches(enabled))
                .flat_map(|module| &module.tests),
        )
        .any(|test| test.name == name && runs_test(selection, enabled, test))
}

fn exclude(args: &[&'static str], names: &BTreeSet<String>) -> Result<Vec<&'static str>, String> {
    let selection = command_selection(args).map_err(|error| error.to_string())?;
    if !selection.exact && (!selection.filters.is_empty() || !selection.skips.is_empty()) {
        return Err("breadth exact exclusions cannot change existing substring filters".to_owned());
    }
    let mut args = args.to_vec();
    if !args.contains(&"--") {
        args.push("--");
    }
    if !selection.exact {
        args.push("--exact");
    }
    for name in names {
        args.extend(["--skip", leak(name.clone())]);
    }
    Ok(args)
}

#[cfg(test)]
#[path = "../../tests/rows/breadth/ownership.rs"]
mod tests;
