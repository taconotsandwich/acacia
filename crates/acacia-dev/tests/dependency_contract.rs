use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::OnceLock;

use cargo_metadata::{DependencyKind, Metadata, MetadataCommand, Node, PackageId};

fn metadata() -> &'static Metadata {
    static METADATA: OnceLock<Metadata> = OnceLock::new();
    METADATA.get_or_init(|| {
        MetadataCommand::new()
            .exec()
            .expect("cargo metadata should describe the acacia workspace")
    })
}

fn node_index(metadata: &Metadata) -> HashMap<PackageId, &Node> {
    metadata
        .resolve
        .as_ref()
        .expect("cargo metadata should include a resolved dependency graph")
        .nodes
        .iter()
        .map(|node| (node.id.clone(), node))
        .collect()
}

fn name_index(metadata: &Metadata) -> HashMap<PackageId, String> {
    metadata
        .packages
        .iter()
        .map(|package| (package.id.clone(), package.name.as_ref().to_string()))
        .collect()
}

fn workspace_member(metadata: &Metadata, name: &str) -> PackageId {
    metadata
        .workspace_members
        .iter()
        .find(|id| {
            metadata
                .packages
                .iter()
                .any(|package| &package.id == *id && package.name == name)
        })
        .cloned()
        .unwrap_or_else(|| panic!("workspace member {name} should exist in cargo metadata"))
}

// Transitive closure of `root` following only edges that carry a non-development
// kind (normal or build). Development edges are excluded so a dev-only tool crate
// depending on the editor does not leak into the boundary checks. The root itself
// is not part of the returned closure. Values are a discovered dependency path,
// as package names from the root, for readable failure messages.
fn non_dev_closure(
    root: &PackageId,
    nodes: &HashMap<PackageId, &Node>,
    names: &HashMap<PackageId, String>,
) -> BTreeMap<String, Vec<String>> {
    let root_name = names.get(root).cloned().unwrap_or_default();
    let mut paths: HashMap<PackageId, Vec<String>> = HashMap::new();
    paths.insert(root.clone(), vec![root_name]);
    let mut queue: VecDeque<PackageId> = VecDeque::new();
    queue.push_back(root.clone());
    while let Some(current) = queue.pop_front() {
        let current_path = paths[&current].clone();
        let Some(node) = nodes.get(&current) else {
            continue;
        };
        for dep in &node.deps {
            let followed = dep
                .dep_kinds
                .iter()
                .any(|info| info.kind != DependencyKind::Development);
            if !followed || paths.contains_key(&dep.pkg) {
                continue;
            }
            let mut next = current_path.clone();
            next.push(names.get(&dep.pkg).cloned().unwrap_or_default());
            paths.insert(dep.pkg.clone(), next);
            queue.push_back(dep.pkg.clone());
        }
    }
    let mut closure = BTreeMap::new();
    for (id, path) in paths {
        if &id == root {
            continue;
        }
        let name = names.get(&id).cloned().unwrap_or_default();
        closure.entry(name).or_insert(path);
    }
    closure
}

fn is_first_party(name: &str) -> bool {
    name == "acacia" || name.starts_with("acacia-")
}

fn is_rapier(name: &str) -> bool {
    name == "rapier2d" || name == "rapier3d" || name.ends_with("-rapier")
}

fn describe(offenders: &BTreeMap<String, Vec<String>>) -> String {
    offenders
        .iter()
        .map(|(name, path)| format!("{name} (via {})", path.join(" -> ")))
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn api_desc_has_no_first_party_dependencies() {
    let metadata = metadata();
    let nodes = node_index(metadata);
    let names = name_index(metadata);
    let root = workspace_member(metadata, "acacia-api-desc");
    let closure = non_dev_closure(&root, &nodes, &names);
    let offenders: BTreeMap<String, Vec<String>> = closure
        .into_iter()
        .filter(|(name, _)| is_first_party(name))
        .collect();
    assert!(
        offenders.is_empty(),
        "acacia-api-desc must stay free of first-party dependencies, found: {}",
        describe(&offenders)
    );
}

#[test]
fn ui_controls_has_no_dependencies() {
    let metadata = metadata();
    let nodes = node_index(metadata);
    let root = workspace_member(metadata, "acacia-ui-controls");
    let node = nodes
        .get(&root)
        .expect("acacia-ui-controls should appear in the resolve graph");
    let deps: Vec<&String> = node.deps.iter().map(|dep| &dep.name).collect();
    assert!(
        deps.is_empty(),
        "acacia-ui-controls must have zero dependencies of any kind, found: {deps:?}"
    );
}

#[test]
fn physics_api_crates_exclude_rapier_backends() {
    let metadata = metadata();
    let nodes = node_index(metadata);
    let names = name_index(metadata);
    for api in ["acacia-physics2d", "acacia-physics3d"] {
        let root = workspace_member(metadata, api);
        let closure = non_dev_closure(&root, &nodes, &names);
        let offenders: BTreeMap<String, Vec<String>> = closure
            .into_iter()
            .filter(|(name, _)| is_rapier(name))
            .collect();
        assert!(
            offenders.is_empty(),
            "{api} must not pull a rapier backend into its dependency closure, found: {}",
            describe(&offenders)
        );
    }
}

#[test]
fn runtime_facing_crates_exclude_the_editor() {
    let metadata = metadata();
    let nodes = node_index(metadata);
    let names = name_index(metadata);
    for crate_name in [
        "acacia",
        "acacia-runtime",
        "acacia-run",
        "acacia-app",
        "acacia-node",
        "acacia-render",
        "acacia-render3d",
        "acacia-ui",
    ] {
        let root = workspace_member(metadata, crate_name);
        let closure = non_dev_closure(&root, &nodes, &names);
        for forbidden in ["acacia-editor", "acacia-editor-shell"] {
            if let Some(path) = closure.get(forbidden) {
                panic!(
                    "{crate_name} must not depend on {forbidden}: {}",
                    path.join(" -> ")
                );
            }
        }
    }
}

#[test]
fn nothing_depends_on_the_editor_shell() {
    let metadata = metadata();
    let nodes = node_index(metadata);
    let names = name_index(metadata);
    let mut offenders = Vec::new();
    for id in &metadata.workspace_members {
        let name = names.get(id).cloned().unwrap_or_default();
        if name == "acacia-editor-shell" {
            continue;
        }
        let closure = non_dev_closure(id, &nodes, &names);
        if let Some(path) = closure.get("acacia-editor-shell") {
            offenders.push(format!("{name} (via {})", path.join(" -> ")));
        }
    }
    assert!(
        offenders.is_empty(),
        "acacia-editor-shell must be a leaf that nothing depends on, found: {}",
        offenders.join(", ")
    );
}

#[test]
fn editor_mcp_tests_request_only_the_fixture_editor_feature() {
    let metadata = metadata();
    let package_id = workspace_member(metadata, "acacia-editor-mcp");
    let package = metadata
        .packages
        .iter()
        .find(|package| package.id == package_id)
        .expect("acacia-editor-mcp should appear in cargo metadata");
    let editor_dependencies = package
        .dependencies
        .iter()
        .filter(|dependency| dependency.name == "acacia-editor")
        .collect::<Vec<_>>();

    assert_eq!(
        editor_dependencies.len(),
        1,
        "acacia-editor-mcp must declare exactly one direct acacia-editor dependency"
    );
    let editor = editor_dependencies[0];
    assert_eq!(
        editor.kind,
        DependencyKind::Development,
        "the editor must remain test-only for acacia-editor-mcp"
    );
    assert!(
        !editor.uses_default_features,
        "MCP tests must not enable the editor's broad default feature set"
    );
    assert_eq!(
        editor.features,
        ["import-worker-fixtures"],
        "MCP tests must explicitly request only the fixture-worker path"
    );
}
