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
    arguments_on_host(recipe, std::env::consts::OS)
}

fn arguments_on_host(recipe: &str, host: &str) -> Vec<String> {
    arguments_with_target(recipe, host, None)
}

fn arguments_with_target(recipe: &str, host: &str, target: Option<&str>) -> Vec<String> {
    let mut launcher = Command::new("just");
    if let Some(target) = target {
        launcher.env("CARGO_BUILD_TARGET", target);
    }
    let output = launcher
        .current_dir(workspace_root().unwrap())
        .args(["--set", "lint_host", host, "--dry-run"])
        .arg(format!("_lint-{recipe}"))
        .output()
        .expect("expand the canonical warning recipe");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let command = String::from_utf8(output.stderr).unwrap();
    let mut words = command
        .split_whitespace()
        .filter(|word| *word != "\"$@\"")
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if let Some(position) = words.iter().position(|word| word == "with-benchmark-features") {
        let mut command = Command::new("cargo");
        command
            .current_dir(workspace_root().unwrap())
            .args(&words[1..=position])
            .arg("--print-command")
            .args(&words[position + 1..]);
        if let Some(target) = target {
            command.env("CARGO_BUILD_TARGET", target);
        }
        let output = command.output().expect("expand benchmark feature gates");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        words = serde_json::from_slice(&output.stdout).expect("expanded Cargo arguments");
    }
    assert_eq!(&words[..2], &["cargo", "clippy"]);
    words
}

#[test]
fn runtime_warnings_select_the_libc_desktop_probe_only_on_its_supported_hosts() {
    for host in ["linux", "macos", "windows"] {
        let args = arguments_on_host("runtime", host);
        let features = values(&args, "--features");
        assert_eq!(
            features.contains("acacia-boot-linkcheck/desktop"),
            matches!(host, "linux" | "macos"),
            "{host}"
        );
        assert!(features.contains("acacia-boot-linkcheck/bare"), "{host}");
        assert!(values(&args, "-p").contains("acacia-boot-linkcheck"));
    }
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
    let runtime_args = arguments("runtime");
    let editor_args = arguments("editor");
    let dev_args = arguments("dev");
    let cli_args = arguments("cli");
    let scopes = [&runtime_args, &editor_args, &dev_args, &cli_args];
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
        .filter(|package| {
            !acacia_dev_catalog::rows::EXCLUDED_PACKAGES
                .iter()
                .any(|(excluded, _)| *excluded == package.name.as_str())
        })
        .map(|package| package.name.to_string())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        scopes
            .iter()
            .flat_map(|args| values(args, "-p"))
            .collect::<BTreeSet<_>>(),
        workspace
    );
    let inventory =
        CargoInventory::workspace(&workspace_root().unwrap()).expect("load the workspace Cargo target inventory");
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
    for args in scopes {
        let packages = values(args, "-p");
        assert!(args.iter().any(|arg| arg == "--all-targets"));
        assert!(args.iter().any(|arg| arg == "--locked"));
        assert_eq!(&args[args.len() - 3..], &["--", "-D", "warnings"]);
        let mut required = metadata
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
        if !matches!(std::env::consts::OS, "linux" | "macos") {
            required.remove("acacia-boot-linkcheck/desktop");
        }
        let mut module_gated = BTreeSet::new();
        for (name, package) in &inventory.packages {
            if packages.contains(name) {
                let mut features = BTreeSet::new();
                for target in &package.targets {
                    for gate in target.module_feature_gates.values() {
                        enabling_features(&gate.predicate, &mut features);
                    }
                    for gate in target
                        .ungated_tests
                        .iter()
                        .chain(target.module_feature_gates.values().flat_map(|module| &module.tests))
                        .filter_map(|test| test.gate.as_ref())
                    {
                        enabling_features(gate, &mut features);
                    }
                }
                module_gated.extend(features.iter().map(|feature| format!("{name}/{feature}")));
            }
        }
        let listed = values(args, "--features");
        let unlinted = required.difference(&listed).collect::<Vec<_>>();
        assert!(
            unlinted.is_empty(),
            "every supported feature-gated Cargo target must be linted: {unlinted:?}"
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

#[test]
fn benchmark_feature_helper_ignores_cross_build_target_for_one_selection() {
    let arguments = arguments_with_target("editor", std::env::consts::OS, Some("uninstalled-cross-target"));
    assert!(
        values(&arguments, "--features")
            .iter()
            .any(|feature| feature.ends_with("/benchmarks"))
    );
}
