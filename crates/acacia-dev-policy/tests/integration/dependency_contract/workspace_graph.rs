use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::OnceLock;

use cargo_metadata::{DependencyKind, Metadata, MetadataCommand, Node, Package, PackageId};

pub(crate) fn metadata() -> &'static Metadata {
    static METADATA: OnceLock<Metadata> = OnceLock::new();
    METADATA.get_or_init(|| {
        MetadataCommand::new()
            .exec()
            .expect("cargo metadata should describe the acacia workspace")
    })
}

pub(crate) fn node_index(metadata: &Metadata) -> HashMap<PackageId, &Node> {
    metadata
        .resolve
        .as_ref()
        .expect("cargo metadata should include a resolved dependency graph")
        .nodes
        .iter()
        .map(|node| (node.id.clone(), node))
        .collect()
}

pub(crate) fn name_index(metadata: &Metadata) -> HashMap<PackageId, String> {
    metadata
        .packages
        .iter()
        .map(|package| (package.id.clone(), package.name.as_ref().to_string()))
        .collect()
}

pub(crate) fn workspace_packages(metadata: &Metadata) -> Vec<&Package> {
    let mut packages: Vec<&Package> = metadata
        .packages
        .iter()
        .filter(|package| metadata.workspace_members.contains(&package.id))
        .collect();
    packages.sort_by(|left, right| left.name.as_ref().cmp(right.name.as_ref()));
    packages
}

pub(crate) fn workspace_member(metadata: &Metadata, name: &str) -> PackageId {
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
pub(crate) fn non_dev_closure(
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

pub(crate) fn is_first_party(name: &str) -> bool {
    name == "acacia" || name.starts_with("acacia-")
}

pub(crate) fn is_rapier(name: &str) -> bool {
    name == "rapier2d" || name == "rapier3d" || name.ends_with("-rapier")
}

pub(crate) fn describe(offenders: &BTreeMap<String, Vec<String>>) -> String {
    offenders
        .iter()
        .map(|(name, path)| format!("{name} (via {})", path.join(" -> ")))
        .collect::<Vec<_>>()
        .join(", ")
}
