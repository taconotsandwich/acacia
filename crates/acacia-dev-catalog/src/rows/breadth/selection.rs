use super::*;

// Windows includes Cargo's executable and forwarded harness arguments in its
// 32,767 UTF-16 unit command line. Leave room for both absolute executable paths.
const ARGUMENT_BUDGET: usize = 16_000;

fn units(args: &[&str]) -> usize {
    args.iter().map(|arg| arg.encode_utf16().count() + 3).sum()
}

fn verifier_target_name(name: &str) -> String {
    name.replace('_', "-")
}

pub(super) fn bounded(
    row: Row,
    inventory: &CargoInventory,
    exclusions: &BTreeMap<ExecutingTarget, BTreeSet<String>>,
    names: &BTreeSet<String>,
) -> Result<Vec<Row>, String> {
    let excluded = exclude(&row.args, names)?;
    if units(&excluded) <= ARGUMENT_BUDGET {
        return Ok(vec![Row {
            args: excluded,
            ..row
        }]);
    }
    split(row, inventory, exclusions)
}

fn split(
    row: Row,
    inventory: &CargoInventory,
    exclusions: &BTreeMap<ExecutingTarget, BTreeSet<String>>,
) -> Result<Vec<Row>, String> {
    let RowKind::Libtest(libtest) = &row.kind else {
        return Err("only libtest rows can partition their tests".to_owned());
    };
    let selection = command_selection(&row.args)?;
    if !selection.cargo.targets.is_empty()
        || !selection.filters.is_empty()
        || !selection.skips.is_empty()
    {
        return Err(format!(
            "{}: cannot partition a prefiltered breadth command",
            row.id
        ));
    }
    let package = libtest.suites[0].package;
    let enabled = enabled_features(package, &inventory.packages[package], &selection.cargo)?;
    let end = row
        .args
        .iter()
        .position(|arg| *arg == "--")
        .unwrap_or(row.args.len());
    let mut suites = libtest.suites.clone();
    // Keep the original step ID for its library suite.
    suites.sort_by_key(|suite| match suite.target {
        CargoTestTarget::Lib => (0, ""),
        CargoTestTarget::Bin(name) => (1, name),
        CargoTestTarget::DocTests(name) => (2, name),
        CargoTestTarget::IntegrationTest(name) => (3, name),
    });
    let mut rows = Vec::new();
    for suite in suites {
        let target = identity(suite.target);
        let excluded = exclusions.get(&target).cloned().unwrap_or_default();
        let (suffix, selector) = match suite.target {
            CargoTestTarget::Lib => ("lib".to_owned(), vec!["--lib"]),
            CargoTestTarget::Bin(name) => (
                format!("bin.{}", verifier_target_name(name)),
                vec!["--bin", name],
            ),
            CargoTestTarget::DocTests(_) => ("doc".to_owned(), vec!["--doc"]),
            CargoTestTarget::IntegrationTest(name) => (
                format!("test.{}", verifier_target_name(name)),
                vec!["--test", name],
            ),
        };
        let mut args = row.args[..end].to_vec();
        args.extend(selector);
        args.extend_from_slice(&row.args[end..]);
        if matches!(target, ExecutingTarget::IntegrationTest(_)) && !excluded.is_empty() {
            // Integration inventory is complete and fails closed on unknown
            // test generators. Name the uncovered cases instead of hundreds of
            // GPU exclusions, without changing their feature or ignored modes.
            let built = inventory.packages[package]
                .targets
                .iter()
                .find(|built| {
                    crate::cargo_selection::target_identity(built).as_ref() == Some(&target)
                })
                .ok_or_else(|| format!("missing breadth target {target:?}"))?;
            let retained = built
                .ungated_tests
                .iter()
                .chain(
                    built
                        .module_feature_gates
                        .values()
                        .filter(|module| module.predicate.matches(&enabled))
                        .flat_map(|module| &module.tests),
                )
                .filter(|test| {
                    runs_test(&selection, &enabled, test) && !excluded.contains(&test.name)
                })
                .map(|test| test.name.clone())
                .collect::<BTreeSet<_>>();
            if retained.is_empty() {
                continue;
            }
            let mut base_args = args.clone();
            if !base_args.contains(&"--") {
                base_args.push("--");
            }
            if !selection.exact {
                base_args.push("--exact");
            }
            if units(&base_args) > ARGUMENT_BUDGET {
                return Err(format!(
                    "{}: {suffix} command prefix exceeds the argument budget",
                    row.id
                ));
            }
            let mut chunks = Vec::new();
            let mut chunk = base_args.clone();
            for name in retained {
                let name = leak(name);
                if units(&chunk) + name.encode_utf16().count() + 3 > ARGUMENT_BUDGET {
                    if chunk.len() == base_args.len() {
                        return Err(format!(
                            "{}: {suffix} test name exceeds the argument budget",
                            row.id
                        ));
                    }
                    chunks.push(chunk);
                    chunk = base_args.clone();
                }
                chunk.push(name);
            }
            chunks.push(chunk);
            for (part, args) in chunks.into_iter().enumerate() {
                let mut selected = row.clone();
                if !rows.is_empty() || part > 0 {
                    let suffix = if part == 0 {
                        suffix.clone()
                    } else {
                        format!("{suffix}.{}", part + 1)
                    };
                    selected.id = leak(format!("{}.{}", row.id, suffix));
                }
                selected.args = args;
                selected.kind = RowKind::Libtest(crate::rows::Libtest {
                    package_wide: false,
                    suites: vec![suite.clone()],
                    capability: libtest.capability,
                });
                rows.push(selected);
            }
            continue;
        } else if !excluded.is_empty() {
            args = exclude(&args, &excluded)?;
        }
        if units(&args) > ARGUMENT_BUDGET {
            return Err(format!(
                "{}: {suffix} selection still exceeds the argument budget",
                row.id
            ));
        }
        let mut selected = row.clone();
        if !rows.is_empty() {
            selected.id = leak(format!("{}.{suffix}", row.id));
        }
        selected.args = args;
        selected.kind = RowKind::Libtest(crate::rows::Libtest {
            package_wide: false,
            suites: vec![suite],
            capability: libtest.capability,
        });
        rows.push(selected);
    }
    Ok(rows)
}

#[cfg(test)]
#[path = "../../tests/rows/breadth/selection.rs"]
mod tests;
