use std::collections::BTreeSet;

use crate::cargo_inventory::CargoInventory;

use super::policy::valid_package;

/// Packages whose test coverage comes from named steps instead of breadth steps.
///
/// Every entry must be executed by at least one named non-breadth `cargo test`
/// step with exact libtest or custom-harness evidence, so the list cannot decay
/// into an unverified allowlist.
pub const NAMED_STEP_PACKAGES: &[&str] = &[
    "acacia-bench",
    // The no-std tier's isolation steps and the linux tier's QEMU boot run all its tests.
    "acacia-boot-linkcheck",
    "acacia-dev-catalog",
    "acacia-dev-check",
    "acacia-dev-docs",
    "acacia-dev-fixtures",
    "acacia-dev-formal",
    "acacia-dev-inspect",
    "acacia-dev-policy",
    "acacia-dev-probe",
    "acacia-dev-support",
    "acacia-ecs",
    "acacia-editor",
    "acacia-editor-mcp",
    "acacia-editor-play",
    "acacia-editor-runtime",
    "acacia-import-cli",
    "acacia-ltc-table",
    "acacia-physics2d",
    "acacia-physics2d-rapier",
    "acacia-physics3d",
    "acacia-physics3d-rapier",
    "acacia-script-rs",
    "acacia-test",
    "acacia-test-derive",
    "acacia-test-host",
    "acacia-test-runner",
    "acacia-tree",
    "acacia-video",
    // The crate only builds on Linux and Windows, where gpu.video-vulkan-decode
    // runs it; on the macOS breadth host it holds no tests.
    "acacia-video-vulkan",
    "acacia-winit",
];

/// Packages that claim no test coverage at all, each with a reasoned rationale.
pub const EXCLUDED_PACKAGES: &[(&str, &str)] = &[
    (
        "acacia-acceptance",
        "acacia-acceptance is excluded from the verifier until its redesign is decided.",
    ),
    (
        "acacia-acceptance-native-script-probe",
        "acacia-acceptance-native-script-probe is excluded with acacia-acceptance, the only package that loads it.",
    ),
];

pub fn breadth_packages(inventory: &CargoInventory) -> Result<BTreeSet<String>, String> {
    coverage_partition(inventory, NAMED_STEP_PACKAGES, EXCLUDED_PACKAGES).map(|(breadth, _)| breadth)
}

pub fn coverage_partition(
    inventory: &CargoInventory,
    named_rows: &[&str],
    excluded_rows: &[(&str, &str)],
) -> Result<(BTreeSet<String>, BTreeSet<String>), String> {
    let named = validated_list(named_rows, "named-step coverage list")?;
    let excluded = validated_exclusions(excluded_rows)?;
    validate_disjoint(&named, &excluded)?;
    validate_claims_live(inventory, &named, &excluded)?;
    let breadth = inventory
        .packages
        .keys()
        .filter(|package| !named.contains(*package) && !excluded.contains(*package))
        .cloned()
        .collect();
    Ok((breadth, named))
}

fn validated_list(packages: &[&str], label: &str) -> Result<BTreeSet<String>, String> {
    let mut previous: Option<&str> = None;
    let mut validated = BTreeSet::new();
    for package in packages {
        if !valid_package(package) {
            return Err(format!("{label} has a noncanonical package `{package}`"));
        }
        if previous.is_some_and(|previous| previous >= *package) {
            return Err(format!("{label} must be strictly sorted and unique at `{package}`"));
        }
        validated.insert((*package).to_owned());
        previous = Some(package);
    }
    Ok(validated)
}

fn validated_exclusions(rows: &[(&str, &str)]) -> Result<BTreeSet<String>, String> {
    let packages = rows.iter().map(|(package, _)| *package).collect::<Vec<_>>();
    let validated = validated_list(&packages, "package exclusion ledger")?;
    for (package, rationale) in rows {
        let canonical = !rationale.is_empty()
            && *rationale == rationale.trim()
            && !rationale.chars().any(char::is_control)
            && rationale.contains(package)
            && rationale.contains("excluded");
        if !canonical {
            return Err(format!(
                "package exclusion `{package}` requires a canonical subject-specific rationale"
            ));
        }
    }
    Ok(validated)
}

fn validate_disjoint(named: &BTreeSet<String>, excluded: &BTreeSet<String>) -> Result<(), String> {
    let shared = named.intersection(excluded).cloned().collect::<Vec<_>>();
    if !shared.is_empty() {
        return Err(format!(
            "workspace package coverage must claim each package once; the named-step coverage list and the package exclusion ledger both claim {shared:?}"
        ));
    }
    Ok(())
}

fn validate_claims_live(
    inventory: &CargoInventory,
    named: &BTreeSet<String>,
    excluded: &BTreeSet<String>,
) -> Result<(), String> {
    let live = inventory.packages.keys().cloned().collect::<BTreeSet<_>>();
    let stale = named
        .iter()
        .chain(excluded)
        .filter(|package| !live.contains(*package))
        .cloned()
        .collect::<Vec<_>>();
    if !stale.is_empty() {
        return Err(format!(
            "workspace package coverage claims packages absent from live Cargo metadata: {stale:?}"
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/rows/breadth/partition/mod.rs"]
mod tests;
