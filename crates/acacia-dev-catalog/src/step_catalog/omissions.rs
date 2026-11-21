use std::collections::{BTreeMap, BTreeSet};

use crate::cargo_inventory::{
    CargoInventory, FeaturePredicate, InventoryKind, InventoryPackage, InventoryTarget,
};
use crate::cargo_selection::{ExecutingTarget, target_identity};

const DEFERRED_TARGET_LEDGER: &str = include_str!("deferred_targets.tsv");

/// A Cargo target, with the features that gate it.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct CoverageTarget {
    package: String,
    target: ExecutingTarget,
    required_features: BTreeSet<String>,
    source_feature_gate: Option<FeaturePredicate>,
}

impl CoverageTarget {
    /// `target` of `package`, gated as its metadata target is.
    pub(super) fn executed(
        package_name: &str,
        package: &InventoryPackage,
        target: ExecutingTarget,
    ) -> Self {
        let metadata_target = package
            .targets
            .iter()
            .find(|metadata_target| target_matches(&target, metadata_target));
        Self {
            package: package_name.to_string(),
            required_features: metadata_target
                .map(|target| target.required_features.clone())
                .unwrap_or_default(),
            source_feature_gate: metadata_target
                .and_then(|target| target.source_feature_gate.clone()),
            target,
        }
    }
}

/// Checks the targets no step runs against the deferred-target ledger.
pub(super) fn validate_deferred_target_ledger(
    inventory: &CargoInventory,
    covered: &BTreeSet<CoverageTarget>,
) -> Vec<String> {
    let registered =
        match benchmark_coverage(inventory, include_str!("../../../../benchmarks.toml")) {
            Ok(registered) => registered,
            Err(error) => return vec![error],
        };
    let covered = covered.union(&registered).cloned().collect();
    validate_deferred_target_ledger_text(inventory, &covered, DEFERRED_TARGET_LEDGER)
}

fn benchmark_coverage(
    inventory: &CargoInventory,
    registry: &str,
) -> Result<BTreeSet<CoverageTarget>, String> {
    let registry: toml::Value =
        toml::from_str(registry).map_err(|error| format!("parse benchmarks.toml: {error}"))?;
    let mut covered = BTreeSet::new();
    for section in ["targets", "manual_experiments"] {
        for entry in registry
            .get(section)
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(package_name) = entry.get("package").and_then(toml::Value::as_str) else {
                continue;
            };
            let target = if let Some(name) = entry.get("bench").and_then(toml::Value::as_str) {
                ExecutingTarget::Bench(name.to_owned())
            } else if let Some(name) = entry.get("example").and_then(toml::Value::as_str) {
                ExecutingTarget::Example(name.to_owned())
            } else {
                continue;
            };
            let package = inventory.packages.get(package_name).ok_or_else(|| {
                format!("benchmark registry names unknown Cargo package {package_name}")
            })?;
            if !package
                .targets
                .iter()
                .any(|metadata| target_matches(&target, metadata))
            {
                return Err(format!(
                    "benchmark registry names unknown Cargo target {package_name}:{}",
                    executing_target_label(&target)
                ));
            }
            covered.insert(CoverageTarget::executed(package_name, package, target));
        }
    }
    Ok(covered)
}

pub(super) fn validate_deferred_target_ledger_text(
    inventory: &CargoInventory,
    covered: &BTreeSet<CoverageTarget>,
    ledger: &str,
) -> Vec<String> {
    let expected = match parse_deferred_target_ledger(ledger) {
        Ok(entries) => entries,
        Err(error) => return vec![error],
    };
    let actual = target_omissions(inventory, covered)
        .into_iter()
        .collect::<BTreeSet<_>>();
    let expected_targets = expected.keys().cloned().collect::<BTreeSet<_>>();
    let mut errors = Vec::new();
    let unreviewed = actual
        .difference(&expected_targets)
        .cloned()
        .collect::<Vec<_>>();
    if !unreviewed.is_empty() {
        errors.push(format!(
            "unreviewed Cargo target omissions require exact evidence or a deferred-target rationale: {unreviewed:?}"
        ));
    }
    let stale = expected_targets
        .difference(&actual)
        .cloned()
        .collect::<Vec<_>>();
    if !stale.is_empty() {
        errors.push(format!(
            "deferred-target ledger contains targets that are no longer omitted: {stale:?}"
        ));
    }
    errors
}

fn parse_deferred_target_ledger(ledger: &str) -> Result<BTreeMap<String, String>, String> {
    let mut entries = BTreeMap::new();
    let mut previous: Option<&str> = None;
    for (index, line) in ledger.lines().enumerate() {
        let line_number = index + 1;
        if line.trim() != line || line.is_empty() {
            return Err(format!(
                "deferred-target ledger line {line_number} must be nonempty with no surrounding whitespace"
            ));
        }
        let Some((target, rationale)) = line.split_once('\t') else {
            return Err(format!(
                "deferred-target ledger line {line_number} must contain one tab-separated rationale"
            ));
        };
        if target.is_empty()
            || rationale.is_empty()
            || rationale.trim() != rationale
            || rationale.contains('\t')
        {
            return Err(format!(
                "deferred-target ledger line {line_number} must contain one target and one nonempty rationale"
            ));
        }
        if previous.is_some_and(|previous| previous >= target) {
            return Err(format!(
                "deferred-target ledger targets must be strictly sorted and unique at line {line_number}: `{target}`"
            ));
        }
        entries.insert(target.to_string(), rationale.to_string());
        previous = Some(target);
    }
    Ok(entries)
}

/// The workspace's targets outside `covered`, as sorted unique labels.
pub(super) fn target_omissions(
    inventory: &CargoInventory,
    covered: &BTreeSet<CoverageTarget>,
) -> Vec<String> {
    let mut inventory_targets = BTreeSet::new();
    for (package_name, package) in &inventory.packages {
        for target in &package.targets {
            if let Some(identity) = target_identity(target) {
                inventory_targets.insert(CoverageTarget {
                    package: package_name.clone(),
                    target: identity,
                    required_features: target.required_features.clone(),
                    source_feature_gate: target.source_feature_gate.clone(),
                });
            }
            if target.kind == InventoryKind::Library && target.doctest {
                inventory_targets.insert(CoverageTarget {
                    package: package_name.clone(),
                    target: ExecutingTarget::DocTests(target.name.clone()),
                    required_features: target.required_features.clone(),
                    source_feature_gate: target.source_feature_gate.clone(),
                });
            }
        }
    }
    inventory_targets
        .difference(covered)
        .map(coverage_target_label)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub fn target_matches(target: &ExecutingTarget, metadata_target: &InventoryTarget) -> bool {
    match target {
        ExecutingTarget::Library => metadata_target.kind == InventoryKind::Library,
        ExecutingTarget::DocTests(name) => {
            metadata_target.kind == InventoryKind::Library && metadata_target.name == *name
        }
        ExecutingTarget::Binary(name) => {
            metadata_target.kind == InventoryKind::Binary && metadata_target.name == *name
        }
        ExecutingTarget::IntegrationTest(name) => {
            metadata_target.kind == InventoryKind::IntegrationTest && metadata_target.name == *name
        }
        ExecutingTarget::CustomHarness(name) => {
            metadata_target.kind == InventoryKind::CustomHarness && metadata_target.name == *name
        }
        ExecutingTarget::Example(name) => {
            metadata_target.kind == InventoryKind::Example && metadata_target.name == *name
        }
        ExecutingTarget::Bench(name) => {
            metadata_target.kind == InventoryKind::Bench && metadata_target.name == *name
        }
        ExecutingTarget::Unsupported(_) => false,
    }
}

fn coverage_target_label(target: &CoverageTarget) -> String {
    let feature_suffix = if target.required_features.is_empty() {
        String::new()
    } else {
        format!(
            " [required-features={}]",
            target
                .required_features
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(",")
        )
    };
    let source_suffix = target
        .source_feature_gate
        .as_ref()
        .map(|predicate| format!(" [source-cfg={}]", predicate.canonical()))
        .unwrap_or_default();
    format!(
        "{}:{}{feature_suffix}{source_suffix}",
        target.package,
        executing_target_label(&target.target)
    )
}

pub(super) fn executing_target_label(target: &ExecutingTarget) -> String {
    match target {
        ExecutingTarget::Library => "lib".to_string(),
        ExecutingTarget::DocTests(name) => format!("doc:{name}"),
        ExecutingTarget::Binary(name) => format!("bin:{name}"),
        ExecutingTarget::IntegrationTest(name) => format!("test:{name}"),
        ExecutingTarget::CustomHarness(name) => format!("custom-test:{name}"),
        ExecutingTarget::Example(name) => format!("example:{name}"),
        ExecutingTarget::Bench(name) => format!("bench:{name}"),
        ExecutingTarget::Unsupported(kind) => format!("unsupported:{kind}"),
    }
}

#[cfg(test)]
#[path = "../tests/step_catalog/omissions/mod.rs"]
mod tests;
