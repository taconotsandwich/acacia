use super::workspace_graph::metadata;
use cargo_metadata::DependencyKind;
use std::{collections::BTreeSet, process::Command};

const TOOLS: [&str; 8] = [
    "acacia-dev-check",
    "acacia-dev-catalog",
    "acacia-dev-formal",
    "acacia-dev-probe",
    "acacia-dev-support",
    "acacia-dev-fixtures",
    "acacia-dev-policy",
    "acacia-bench",
];
const UTILITIES: [&str; 10] = [
    "acacia-file-lock",
    "acacia-process-supervisor",
    "acacia-fs",
    "acacia-paths",
    "acacia-chrome-for-testing",
    "acacia-validation",
    "acacia-module-files",
    "acacia-vulkan-host",
    "acacia-engine-packages",
    "acacia-native-libs",
];

#[test]
fn ci_tools_do_not_link_engine_crates() {
    // Resolve each tool independently: the workspace-wide graph unifies optional
    // benchmark features, which deliberately build engine workloads.
    let workspace = metadata();
    let members = workspace
        .packages
        .iter()
        .filter(|package| workspace.workspace_members.contains(&package.id))
        .map(|package| package.name.as_str())
        .collect::<BTreeSet<_>>();
    for tool in TOOLS {
        let output = Command::new("cargo")
            .args([
                "tree",
                "--offline",
                "--locked",
                "--target",
                "all",
                "-p",
                tool,
                "-e",
                "normal,build",
                "--prefix",
                "none",
                "--format",
                "{p}",
            ])
            .current_dir(&workspace.workspace_root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{tool}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let tree = String::from_utf8(output.stdout).unwrap();
        let offenders = tree
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .filter(|name| members.contains(name) && !TOOLS.contains(name) && !UTILITIES.contains(name))
            .collect::<BTreeSet<_>>();
        assert!(
            offenders.is_empty(),
            "{tool} links engine crates {offenders:?}:\n{tree}"
        );
    }
    // Utilities may depend only on this utility set. The process supervisor
    // and paths use file-lock; every other utility is a workspace leaf.
    for utility in UTILITIES {
        let package = workspace.packages.iter().find(|p| p.name == utility).unwrap();
        let offenders = package
            .dependencies
            .iter()
            .filter(|dep| {
                dep.kind != DependencyKind::Development
                    && members.contains(dep.name.as_str())
                    && !(matches!(utility, "acacia-process-supervisor" | "acacia-paths")
                        && dep.name == "acacia-file-lock")
            })
            .map(|dep| dep.name.as_str())
            .collect::<Vec<_>>();
        assert!(
            offenders.is_empty(),
            "{utility} is no longer a utility leaf: {offenders:?}"
        );
    }
}
