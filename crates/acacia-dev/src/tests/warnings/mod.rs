
use std::collections::{BTreeSet, HashMap};

use super::*;

fn contains_pair(args: &[&str], first: &str, second: &str) -> bool {
    args.windows(2)
        .any(|pair| pair[0] == first && pair[1] == second)
}

fn selected_packages(args: &[&'static str]) -> BTreeSet<&'static str> {
    args.windows(2)
        .filter_map(|pair| (pair[0] == "-p").then_some(pair[1]))
        .collect()
}

#[test]
fn warning_inventories_partition_the_workspace() {
    assert!(!RUNTIME_PACKAGES.is_empty());
    assert!(!EDITOR_PACKAGES.is_empty());

    let runtime = RUNTIME_PACKAGES.iter().copied().collect::<BTreeSet<_>>();
    let editor = EDITOR_PACKAGES.iter().copied().collect::<BTreeSet<_>>();
    assert!(
        runtime.is_disjoint(&editor),
        "runtime and editor warning inventories must not overlap"
    );

    let root = workspace_root().expect("workspace root should resolve");
    let metadata = cargo_metadata::MetadataCommand::new()
        .current_dir(root)
        .exec()
        .expect("cargo metadata should describe warning inventory");
    let workspace = metadata
        .packages
        .iter()
        .filter(|package| metadata.workspace_members.contains(&package.id))
        .map(|package| package.name.as_ref())
        .collect::<BTreeSet<_>>();
    let inventory = runtime.union(&editor).copied().collect::<BTreeSet<_>>();
    assert_eq!(
        inventory, workspace,
        "warning inventories must classify every workspace package exactly once"
    );

    let names = metadata
        .packages
        .iter()
        .map(|package| (package.id.clone(), package.name.as_ref()))
        .collect::<HashMap<_, _>>();
    let nodes = metadata
        .resolve
        .as_ref()
        .expect("cargo metadata should include a resolved graph")
        .nodes
        .iter()
        .map(|node| (node.id.clone(), node))
        .collect::<HashMap<_, _>>();
    for package in metadata
        .packages
        .iter()
        .filter(|package| runtime.contains(package.name.as_ref()))
    {
        let node = nodes
            .get(&package.id)
            .expect("workspace package should appear in the resolved graph");
        let editor_dependencies = node
            .deps
            .iter()
            .filter_map(|dependency| names.get(&dependency.pkg).copied())
            .filter(|dependency| editor.contains(dependency))
            .collect::<Vec<_>>();
        assert!(
            editor_dependencies.is_empty(),
            "runtime warning package {} reaches editor packages directly: {editor_dependencies:?}",
            package.name
        );
    }
}

#[test]
fn runtime_run_selects_every_runtime_package() {
    let args = runtime_clean_clippy_args();
    let selected = selected_packages(&args);
    assert!(!args.contains(&"--workspace"));
    assert!(!args.contains(&"--exclude"));
    for package in RUNTIME_PACKAGES {
        assert!(
            selected.contains(package),
            "run A is missing runtime package {package}"
        );
    }
    for package in EDITOR_PACKAGES {
        assert!(
            !selected.contains(package),
            "run A must not compile editor package {package}"
        );
    }
    for feature in RUNTIME_GATED_TARGET_FEATURES {
        assert!(
            contains_pair(&args, "--features", feature),
            "run A is missing gated-target feature {feature}"
        );
    }
    assert!(args.contains(&"--all-targets"));
    assert!(args.contains(&"--locked"));
    assert!(contains_pair(&args, "-D", "warnings"));
}

#[test]
fn editor_run_targets_every_editor_package_with_its_features() {
    let editor_args = editor_clippy_args();
    assert_eq!(
        selected_packages(&editor_args),
        EDITOR_PACKAGES.iter().copied().collect::<BTreeSet<_>>()
    );
    assert!(!editor_args.contains(&"--workspace"));
    assert!(!editor_args.contains(&"--exclude"));
    for feature in EDITOR_GATED_TARGET_FEATURES {
        assert!(
            contains_pair(&editor_args, "--features", feature),
            "run C is missing gated-target feature {feature}"
        );
    }
    assert!(contains_pair(&editor_args, "-D", "warnings"));
}

/// Every `required-features` Cargo target must be compiled by the ratchet
/// run that selects its package. Cargo drops a gated target from an
/// `--all-targets` selection without a word when its features are off, so a
/// new gated target joins the workspace already invisible unless its
/// features join the run with it — this is the pin that refuses.
#[test]
fn gated_target_features_project_every_required_features_target() {
    let root = workspace_root().expect("workspace root should resolve");
    let metadata = cargo_metadata::MetadataCommand::new()
        .current_dir(root)
        .no_deps()
        .exec()
        .expect("cargo metadata should describe the gated-target inventory");
    let mut expected = BTreeSet::new();
    for package in metadata
        .packages
        .iter()
        .filter(|package| metadata.workspace_members.contains(&package.id))
    {
        for target in &package.targets {
            for feature in &target.required_features {
                expected.insert(format!("{}/{feature}", package.name));
            }
        }
    }

    let runs: [(&str, &[&str], Vec<&str>); 2] = [
        (
            "run A",
            RUNTIME_GATED_TARGET_FEATURES,
            RUNTIME_PACKAGES.to_vec(),
        ),
        (
            "run C",
            EDITOR_GATED_TARGET_FEATURES,
            EDITOR_PACKAGES.to_vec(),
        ),
    ];
    let mut declared = BTreeSet::new();
    for (label, features, packages) in &runs {
        let selected = packages.iter().copied().collect::<BTreeSet<_>>();
        for feature in *features {
            let (package, _) = feature
                .split_once('/')
                .unwrap_or_else(|| panic!("{label} feature {feature} must be package-qualified"));
            assert!(
                selected.contains(package),
                "{label} enables {feature} but does not select {package}"
            );
            assert!(
                declared.insert((*feature).to_owned()),
                "{feature} is declared by more than one ratchet run"
            );
        }
    }

    assert_eq!(
        declared, expected,
        "the ratchet's gated-target features must be the exact Cargo metadata projection of \
             every `required-features` target; a target whose features are absent here is never \
             compiled by anything"
    );
}
