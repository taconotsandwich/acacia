//! The zone a workspace member ships in, read from the resolved graph with
//! every feature on: runtime when a runtime root reaches it through normal
//! dependencies, tooling when any shipped root reaches it through normal or
//! build dependencies, dev otherwise.

use std::collections::{HashMap, HashSet};

use cargo_metadata::{CargoOpt, DependencyKind, Metadata, MetadataCommand, Node, PackageId};

const RUNTIME_ROOTS: [&str; 6] = [
    "acacia",
    "acacia-runtime",
    "acacia-runtime-cdylib",
    "acacia-boot",
    "acacia-net-cdylib",
    "acacia-http-server-cdylib",
];
const TOOL_ROOTS: [&str; 6] = [
    "acacia-cli",
    "acacia-editor-app",
    "acacia-editor-cdylib",
    "acacia-editor-mcp",
    "acacia-launcher-app",
    "acacia-play-child",
];

pub(crate) fn metadata() -> Metadata {
    MetadataCommand::new()
        .features(CargoOpt::AllFeatures)
        .exec()
        .expect("cargo metadata should describe the acacia workspace")
}

pub(crate) fn runtime(metadata: &Metadata) -> HashSet<&PackageId> {
    reach(metadata, &RUNTIME_ROOTS, &[DependencyKind::Normal])
}

/// The tooling zone and the runtime zone it contains: every member a shipped
/// root reaches.
pub(crate) fn tooling(metadata: &Metadata) -> HashSet<&PackageId> {
    reach(
        metadata,
        &[RUNTIME_ROOTS, TOOL_ROOTS].concat(),
        &[DependencyKind::Normal, DependencyKind::Build],
    )
}

fn reach<'a>(metadata: &'a Metadata, roots: &[&str], kinds: &[DependencyKind]) -> HashSet<&'a PackageId> {
    let nodes: HashMap<&PackageId, &Node> = metadata
        .resolve
        .as_ref()
        .expect("cargo metadata should include a resolved dependency graph")
        .nodes
        .iter()
        .map(|node| (&node.id, node))
        .collect();
    let mut reached: HashSet<&PackageId> = metadata
        .workspace_packages()
        .into_iter()
        .filter(|package| roots.contains(&package.name.as_str()))
        .map(|package| &package.id)
        .collect();
    assert_eq!(
        reached.len(),
        roots.len(),
        "every zone root {roots:?} is a workspace member"
    );
    let mut queue: Vec<&PackageId> = reached.iter().copied().collect();
    while let Some(id) = queue.pop() {
        for dep in &nodes[id].deps {
            if dep.dep_kinds.iter().any(|info| kinds.contains(&info.kind)) && reached.insert(&dep.pkg) {
                queue.push(&dep.pkg);
            }
        }
    }
    reached
}
