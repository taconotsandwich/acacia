use std::{
    collections::{BTreeSet, HashMap},
    process::Command,
};

use acacia_dev_catalog::cargo_inventory::{CargoInventory, FeaturePredicate};
use acacia_dev_support::workspace_root;

/// Collects the features a gate names outside `not(...)`: the features that
/// enable the gated code rather than disable it.
fn enabling_features(predicate: &FeaturePredicate, features: &mut BTreeSet<String>) {
    match predicate {
        FeaturePredicate::Feature(feature) => {
            features.insert(feature.clone());
        }
        FeaturePredicate::Not(_) => {}
        FeaturePredicate::All(predicates) | FeaturePredicate::Any(predicates) => {
            for predicate in predicates {
                enabling_features(predicate, features);
            }
        }
    }
}

fn arguments(recipe: &str) -> Vec<String> {
    let output = Command::new("just")
        .current_dir(workspace_root().unwrap())
        .args(["--dry-run", recipe])
        .output()
        .expect("expand the canonical warning recipe");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let command = String::from_utf8(output.stderr).unwrap();
    let words = command
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    assert_eq!(&words[..2], &["cargo", "clippy"]);
    words
}

fn values(arguments: &[String], flag: &str) -> BTreeSet<String> {
    arguments
        .windows(2)
        .filter(|pair| pair[0] == flag)
        .map(|pair| pair[1].clone())
        .collect()
}

#[test]
fn warning_recipes_cover_workspace_packages_and_gated_targets() {
    let runtime_args = arguments("warnings-runtime");
    let editor_args = arguments("warnings-editor");
    let runtime = values(&runtime_args, "-p");
    let editor = values(&editor_args, "-p");
    assert!(!runtime.is_empty());
    assert!(!editor.is_empty());
    assert!(runtime.is_disjoint(&editor));
    let metadata = cargo_metadata::MetadataCommand::new()
        .current_dir(workspace_root().unwrap())
        .exec()
        .expect("load the workspace dependency graph");
    let workspace = metadata
        .packages
        .iter()
        .filter(|package| metadata.workspace_members.contains(&package.id))
        .map(|package| package.name.to_string())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        runtime.union(&editor).cloned().collect::<BTreeSet<_>>(),
        workspace
    );
    let inventory = CargoInventory::workspace(&workspace_root().unwrap())
        .expect("load the workspace Cargo target inventory");
    let names = metadata
        .packages
        .iter()
        .map(|package| (&package.id, package.name.as_str()))
        .collect::<HashMap<_, _>>();
    for node in &metadata.resolve.as_ref().unwrap().nodes {
        if runtime.contains(names[&node.id]) {
            for dependency in &node.deps {
                assert!(
                    !editor.contains(names[&dependency.pkg]),
                    "runtime warning package {} reaches editor package {}",
                    names[&node.id],
                    names[&dependency.pkg]
                );
            }
        }
    }
    for (args, packages) in [(&runtime_args, &runtime), (&editor_args, &editor)] {
        assert!(args.iter().any(|arg| arg == "--all-targets"));
        assert!(args.iter().any(|arg| arg == "--locked"));
        assert_eq!(&args[args.len() - 3..], &["--", "-D", "warnings"]);
        let required = metadata
            .packages
            .iter()
            .filter(|package| packages.contains(package.name.as_str()))
            .flat_map(|package| {
                package.targets.iter().flat_map(|target| {
                    target
                        .required_features
                        .iter()
                        .map(|feature| format!("{}/{feature}", package.name))
                })
            })
            .collect::<BTreeSet<_>>();
        let mut module_gated = BTreeSet::new();
        for (name, package) in &inventory.packages {
            if packages.contains(name) {
                let mut features = BTreeSet::new();
                for gate in package
                    .targets
                    .iter()
                    .flat_map(|target| target.module_feature_gates.values())
                {
                    enabling_features(&gate.predicate, &mut features);
                }
                module_gated.extend(features.iter().map(|feature| format!("{name}/{feature}")));
            }
        }
        let listed = values(args, "--features");
        let unlinted = required.difference(&listed).collect::<Vec<_>>();
        assert!(
            unlinted.is_empty(),
            "every feature-gated Cargo target must be linted: {unlinted:?}"
        );
        let unexplained = listed
            .iter()
            .filter(|feature| !required.contains(*feature) && !module_gated.contains(*feature))
            .collect::<Vec<_>>();
        assert!(
            unexplained.is_empty(),
            "every linted feature must gate a Cargo target or an integration test module: {unexplained:?}"
        );
    }
}
