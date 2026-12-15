use std::{cmp::Reverse, collections::BTreeSet, ffi::OsStr};

use crate::{
    cargo_hack::matrix::{self, Check, Package, Target},
    cargo_inventory::{CargoInventory, InventoryKind, InventoryPackage},
};

use super::{Host, Row, RowKind};

const MAX_FEATURE_SETS_PER_ROW: usize = 12;

pub fn feature_coverage_rows(inventory: &CargoInventory, jobs: Option<&OsStr>) -> Result<Vec<Row>, String> {
    let lanes = acacia_dev_support::positive_env_usize("ACACIA_CHECK_JOBS", jobs, 1)
        .map_err(|error| error.to_string())?;
    let mut rows = Vec::new();
    for (name, inventory_package) in &inventory.packages {
        if super::EXCLUDED_PACKAGES
            .iter()
            .any(|(excluded, _)| *excluded == name.as_str())
        {
            continue;
        }
        // Dependency aliases describe every direct dependency kind. Follow
        // workspace aliases transitively and ignore external crates.
        let dependency_size = workspace_dependency_closure(inventory, name);
        let package = Package {
            name,
            features: &inventory_package.features,
            library: inventory_package
                .targets
                .iter()
                .any(|target| target.kind == InventoryKind::Library),
        };
        for check in matrix::package_checks(&package)? {
            let sets = feature_sets(inventory_package, &package, &check);
            for (part_sets, row) in partitioned_feature_rows(name, check, lanes, sets) {
                rows.push((part_sets.saturating_mul(dependency_size), row));
            }
        }
    }
    // Stable sorting keeps the package, target and mode order for equal costs.
    rows.sort_by_key(|(cost, _)| Reverse(*cost));
    Ok(rows.into_iter().map(|(_, row)| row).collect())
}

fn workspace_dependency_closure(inventory: &CargoInventory, root: &str) -> usize {
    let mut visited = BTreeSet::new();
    let mut pending = vec![root.to_owned()];
    while let Some(package_name) = pending.pop() {
        if !visited.insert(package_name.clone()) {
            continue;
        }
        let package = inventory
            .packages
            .get(&package_name)
            .expect("a queued workspace package is present in the inventory");
        pending.extend(
            package
                .dependency_features
                .keys()
                .filter(|dependency| inventory.packages.contains_key(dependency.as_str()))
                .cloned(),
        );
    }
    visited.len()
}

// The matrix runs a baseline, each selected feature, and either all features
// or pairs up to depth two. Implied pairs and mutually exclusive pairs are
// omitted by cargo-hack. Cargo metadata adds implicit dep features that
// cargo-hack does not put in its feature matrix.
fn feature_sets(inventory_package: &InventoryPackage, package: &Package<'_>, check: &Check) -> usize {
    if check.mode == "baseline" {
        return 1;
    }
    let option = |name| {
        check
            .args
            .windows(2)
            .find(|args| args[0] == name)
            .map(|args| args[1].as_str())
    };
    let excluded = option("--exclude-features")
        .into_iter()
        .flat_map(|features| features.split(','))
        .collect::<BTreeSet<_>>();
    let available = package
        .features
        .keys()
        .map(String::as_str)
        .filter(|feature| !implicit_dependency_feature(inventory_package, feature))
        .collect::<Vec<_>>();
    let selected = match option("--include-features") {
        Some(features) => features.split(',').collect::<Vec<_>>(),
        None => available.clone(),
    };
    let selected = selected
        .into_iter()
        .filter(|feature| !excluded.contains(feature))
        .collect::<Vec<_>>();
    let mut count = 1 + selected.len();
    if check.mode == "pairs" {
        let closures = selected
            .iter()
            .map(|feature| feature_closure(package, feature))
            .collect::<Vec<_>>();
        let exclusive = option("--mutually-exclusive-features")
            .into_iter()
            .flat_map(|features| features.split(','))
            .collect::<BTreeSet<_>>();
        for (i, left) in selected.iter().enumerate() {
            for (j, right) in selected.iter().enumerate().skip(i + 1) {
                if !closures[i].contains(right)
                    && !closures[j].contains(left)
                    && (closures[i].is_disjoint(&exclusive) || closures[j].is_disjoint(&exclusive))
                {
                    count += 1;
                }
            }
        }
    } else if runs_all_features(inventory_package, &available, check) {
        count += 1;
    }
    count
}

fn implicit_dependency_feature(inventory_package: &InventoryPackage, feature: &str) -> bool {
    inventory_package.dependency_features.get(feature) == Some(&true)
        && inventory_package
            .features
            .get(feature)
            .is_some_and(|members| members.len() == 1 && members[0].strip_prefix("dep:") == Some(feature))
}

fn runs_all_features(inventory_package: &InventoryPackage, available: &[&str], check: &Check) -> bool {
    if check.args.iter().any(|arg| arg == "--exclude-all-features") {
        return false;
    }
    let optional = available
        .iter()
        .filter(|feature| inventory_package.dependency_features.get(**feature) == Some(&true))
        .count();
    optional != 0 || available.len() - optional > 1
}

fn feature_closure<'a>(package: &'a Package<'_>, feature: &'a str) -> BTreeSet<&'a str> {
    let mut enabled = BTreeSet::new();
    let mut pending = vec![feature];
    while let Some(feature) = pending.pop() {
        if enabled.insert(feature) {
            pending.extend(
                package
                    .features
                    .get(feature)
                    .into_iter()
                    .flatten()
                    .map(String::as_str)
                    .filter(|member| !member.starts_with("dep:") && !member.contains('/')),
            );
        }
    }
    enabled
}

fn partitioned_feature_rows(package: &str, check: Check, lanes: usize, feature_sets: usize) -> Vec<(usize, Row)> {
    // CI's twelve-set editor app row exceeded 1200 seconds. Even alone at
    // 4 CPUs / 4 GiB it takes 510 seconds cold and 110 warm; smaller chunks
    // leave headroom when feature rows share a worker.
    let max_feature_sets = match (package, check.target, check.mode) {
        ("acacia-editor-app", Target::Linux, "each") => 6,
        _ => MAX_FEATURE_SETS_PER_ROW,
    };
    let partitions = feature_sets.div_ceil(max_feature_sets);
    // cargo-hack partitions its ordered command list into contiguous chunks.
    let part_sets = feature_sets.div_ceil(partitions);
    (1..=partitions)
        .map(|part| {
            let mut args = check.args.clone();
            if partitions > 1 {
                args.extend(["--partition".to_owned(), format!("{part}/{partitions}")]);
            }
            let mut row = feature_row(
                package,
                Check {
                    target: check.target,
                    args,
                    mode: check.mode,
                },
                lanes,
            );
            if partitions > 1 {
                row.id = leak(format!("{}.part-{part}-of-{partitions}", row.id));
                row.name = leak(format!("{} (part {part} of {partitions})", row.name));
            }
            (part_sets, row)
        })
        .collect()
}

pub fn feature_row(package: &str, check: Check, lanes: usize) -> Row {
    let target = check.target.triple();
    let id = leak(format!(
        "feature-coverage.{}.{target}.{}",
        step_fragment(package),
        check.mode
    ));
    let name = leak(format!("{package} {target} {} feature coverage", check.mode));
    // Each row runs in the tier of its host: the bare rows check the pinned
    // aarch64-unknown-none target, the no-std platform.
    let (host, tiers): (_, &'static [&'static str]) = match check.target {
        Target::Linux => (Host::LinuxX86_64, &["linux"]),
        Target::Macos => (Host::MacOsAarch64, &["macos"]),
        Target::Bare => (Host::NoStd, &["no-std"]),
        Target::Windows => (Host::Windows, &["windows"]),
    };
    let timeout = timeout(package, check.target);
    Row {
        id,
        name,
        args: check.args.into_iter().map(leak).collect(),
        timeout,
        host,
        tiers,
        env: Vec::new(),
        workspace_env: Vec::new(),
        waits: &[],
        // Concurrent rows claim the first free lane in dev-check; run-steps
        // limits their count through --jobs.
        kind: RowKind::FeatureCheck { lanes },
    }
}

/// Cold Windows GNU builds outlast the default: acacia-audio's row took
/// 1,971 seconds and acacia-script-cs's 1,202, against 151 and 250 warm.
fn timeout(package: &str, target: Target) -> u64 {
    match (package, target) {
        ("acacia-audio" | "acacia-script-cs", Target::Windows) => 2_400,
        _ => 1_200,
    }
}

fn step_fragment(value: &str) -> String {
    let mut fragment = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' {
            fragment.push(char::from(byte));
        } else {
            fragment.push('_');
            fragment.push_str(&format!("{byte:02x}"));
        }
    }
    fragment
}

fn leak(value: String) -> &'static str {
    Box::leak(value.into_boxed_str())
}
