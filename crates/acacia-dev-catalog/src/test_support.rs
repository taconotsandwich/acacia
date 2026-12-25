//! Inventories and steps made up for tests, here and in the crates that read
//! the catalog.

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    cargo_inventory::{
        CargoInventory, FeaturePredicate, GatedModule, InventoryKind, InventoryPackage, InventoryTarget, ModuleTest,
    },
    step_catalog::CatalogStep,
};

pub fn fixture_inventory(targets: Vec<InventoryTarget>) -> CargoInventory {
    CargoInventory {
        packages: BTreeMap::from([(
            "fixture".to_string(),
            InventoryPackage {
                features: BTreeMap::from([("gated".to_string(), Vec::new())]),
                dependency_features: BTreeMap::new(),
                dependency_available_features: BTreeMap::new(),
                targets,
            },
        )]),
    }
}

pub fn fixture_test(name: &str, custom: bool) -> InventoryTarget {
    InventoryTarget {
        name: name.to_string(),
        target_kind: "test".to_owned(),
        kind: if custom {
            InventoryKind::CustomHarness
        } else {
            InventoryKind::IntegrationTest
        },
        required_features: BTreeSet::from(["gated".to_string()]),
        source_feature_gate: None,
        modules: BTreeMap::new(),
        module_feature_gates: BTreeMap::new(),
        ungated_tests: Vec::new(),
        tested_by_default: true,
        benched_by_default: false,
        uses_libtest_harness: !custom,
        doctest: false,
    }
}

/// A target with no feature gate, which `cargo test` runs by default unless
/// it is an example or a benchmark.
pub fn fixture_target(name: &str, target_kind: &str, kind: InventoryKind) -> InventoryTarget {
    InventoryTarget {
        name: name.to_owned(),
        target_kind: target_kind.to_owned(),
        tested_by_default: !matches!(kind, InventoryKind::Example | InventoryKind::Bench),
        benched_by_default: kind == InventoryKind::Bench,
        uses_libtest_harness: kind != InventoryKind::CustomHarness,
        kind,
        required_features: BTreeSet::new(),
        source_feature_gate: None,
        modules: BTreeMap::new(),
        module_feature_gates: BTreeMap::new(),
        ungated_tests: Vec::new(),
        doctest: false,
    }
}

/// The module `name`, gated on `predicate`, holding one unignored test
/// `<name>::case`.
pub fn gated_module(name: &str, predicate: FeaturePredicate) -> GatedModule {
    GatedModule {
        predicate,
        tests: vec![ModuleTest {
            name: format!("{name}::case"),
            gate: None,
            ignored: false,
        }],
    }
}

/// A step that runs `command` anywhere, with no tiers, probe, environment or
/// producers.
pub fn catalog_step(id: &str, kind: Option<&str>, command: &[&str]) -> CatalogStep {
    CatalogStep {
        needs: Vec::new(),
        id: id.to_owned(),
        tiers: Vec::new(),
        host: "any".to_owned(),
        probes: Vec::new(),
        resources: Vec::new(),
        kind: kind.map(str::to_owned),
        packages: Vec::new(),
        play_packages: Vec::new(),
        profile_full: false,
        rewritten: false,
        left_out_reason: None,
        env: BTreeMap::new(),
        unset: Vec::new(),
        command: owned(command),
        lines: vec![owned(command)],
        dependencies: Vec::new(),
    }
}

/// `command` with `--no-fail-fast` before its harness arguments when it runs
/// cargo tests, as the catalog requires of a step that runs more than one
/// target; any other command as it is.
pub fn no_fail_fast<'a>(command: &[&'a str]) -> Vec<&'a str> {
    let mut command = command.to_vec();
    if matches!(
        command.as_slice(),
        ["cargo", "test", ..] | ["cargo", "nextest", "run", ..]
    ) {
        let separator = command.iter().position(|word| *word == "--").unwrap_or(command.len());
        command.insert(separator, "--no-fail-fast");
    }
    command
}

pub(crate) fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}
