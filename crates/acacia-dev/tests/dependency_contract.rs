use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::OnceLock;

use cargo_metadata::{DependencyKind, Metadata, MetadataCommand, Node, Package, PackageId};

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

fn workspace_packages(metadata: &Metadata) -> Vec<&Package> {
    let mut packages: Vec<&Package> = metadata
        .packages
        .iter()
        .filter(|package| metadata.workspace_members.contains(&package.id))
        .collect();
    packages.sort_by(|left, right| left.name.as_ref().cmp(right.name.as_ref()));
    packages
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

// ---------------------------------------------------------------------------
// Dimension taxonomy.
//
// The workspace compiles two world dimensions behind one canonical gate pair,
// `dimension-2d` and `dimension-3d`. Everything below is a property of the real
// dependency and feature tables, never of a feature name: `lighting-2d`
// (acacia-render2d), `physics-2d`/`physics-3d` (acacia-tilemap, acacia-terrain,
// acacia-vfx), `particles2d`/`particles3d` (acacia-vfx) and `post3d`
// (acacia-post) all carry a dimension in their name while gating an optional
// dependency or a rendering domain rather than a world dimension, so a
// name-shaped check would report all four as cross-dimension edges.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Dimension {
    Two,
    Three,
}

impl Dimension {
    const ALL: [Dimension; 2] = [Dimension::Two, Dimension::Three];

    fn gate(self) -> &'static str {
        match self {
            Dimension::Two => "dimension-2d",
            Dimension::Three => "dimension-3d",
        }
    }

    fn other(self) -> Self {
        match self {
            Dimension::Two => Dimension::Three,
            Dimension::Three => Dimension::Two,
        }
    }
}

// Exact match against the canonical pair. H8 collapsed the one surviving
// variant (`internal-core2d`/`internal-core3d`) onto these names, so an exact
// match is both sufficient and the only test that cannot pick up a lookalike.
fn gate_dimension(feature: &str) -> Option<Dimension> {
    Dimension::ALL
        .into_iter()
        .find(|dimension| dimension.gate() == feature)
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Guard {
    // Selected unconditionally by a dependency declaration.
    DependencyTable,
    // Selected by a feature of the depending crate.
    Feature(String),
}

impl Guard {
    // An activation is gate-guarded when a crate performs it from inside its
    // own gate of the same dimension. That shape is dimension-preserving by
    // construction: enabling `dimension-2d` on the crate can never enable
    // `dimension-3d` on the dependency. It is how the aggregation layer
    // (acacia-runtime, acacia-scripting-ffi, acacia-script-cs) fans the gate
    // out over ten dependencies at once without ever joining the two.
    fn guards(&self, dimension: Dimension) -> bool {
        matches!(self, Guard::Feature(feature) if feature == dimension.gate())
    }

    fn describe(&self) -> String {
        match self {
            Guard::DependencyTable => "dependency table".to_string(),
            Guard::Feature(feature) => format!("feature `{feature}`"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Activation {
    dependency: String,
    dimension: Dimension,
    guard: Guard,
}

// Every dimension gate `package` turns on for one of its non-development
// dependencies, from both places a manifest can do it: the `features` list of
// a dependency declaration, and a `dep/dimension-Nd` (or `dep?/dimension-Nd`)
// entry of one of the crate's own features. Development edges are excluded for
// the same reason `non_dev_closure` excludes them -- a test-only dependency
// puts nothing into anyone's shipped graph. The result is sorted, so failure
// messages do not depend on manifest or filesystem order.
fn dimension_activations(package: &Package) -> Vec<Activation> {
    let shipped: BTreeSet<&str> = package
        .dependencies
        .iter()
        .filter(|dependency| dependency.kind != DependencyKind::Development)
        .map(|dependency| dependency.name.as_str())
        .collect();
    let mut activations = Vec::new();
    for dependency in &package.dependencies {
        if dependency.kind == DependencyKind::Development {
            continue;
        }
        for feature in &dependency.features {
            if let Some(dimension) = gate_dimension(feature) {
                activations.push(Activation {
                    dependency: dependency.name.clone(),
                    dimension,
                    guard: Guard::DependencyTable,
                });
            }
        }
    }
    for (feature, entries) in &package.features {
        for entry in entries {
            let Some((dependency, selected)) = entry.split_once('/') else {
                continue;
            };
            let dependency = dependency.trim_end_matches('?');
            if !shipped.contains(dependency) {
                continue;
            }
            if let Some(dimension) = gate_dimension(selected) {
                activations.push(Activation {
                    dependency: dependency.to_string(),
                    dimension,
                    guard: Guard::Feature(feature.clone()),
                });
            }
        }
    }
    activations.sort();
    activations.dedup();
    activations
}

// The dimensions a crate commits its own build to. Exactly one means the crate
// is dimension-owned (acacia-light2d, acacia-terrain, ...); both means it
// either forwards its own gate or aggregates; none means dimension-neutral --
// acacia-vfx is the notable member, holding both particle backends behind
// `particles2d`/`particles3d` while activating no gate at all.
fn dimension_commitments(metadata: &Metadata) -> BTreeMap<String, BTreeSet<Dimension>> {
    let mut commitments: BTreeMap<String, BTreeSet<Dimension>> = BTreeMap::new();
    for package in workspace_packages(metadata) {
        let entry = commitments
            .entry(package.name.as_ref().to_string())
            .or_default();
        for activation in dimension_activations(package) {
            entry.insert(activation.dimension);
        }
    }
    commitments
}

// The gates a crate's default feature set reaches through its own features.
// acacia-node is the workspace's one dual-default crate, so a dependency on it
// that keeps default features on is a both-dimension edge with no gate at all.
fn default_dimensions(package: &Package) -> BTreeSet<Dimension> {
    let mut reached = BTreeSet::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut queue: Vec<&str> = package
        .features
        .get("default")
        .map(|entries| entries.iter().map(String::as_str).collect())
        .unwrap_or_default();
    while let Some(entry) = queue.pop() {
        if entry.contains('/') || !seen.insert(entry) {
            continue;
        }
        if let Some(dimension) = gate_dimension(entry) {
            reached.insert(dimension);
        }
        if let Some(nested) = package.features.get(entry) {
            queue.extend(nested.iter().map(String::as_str));
        }
    }
    reached
}

// The crates allowed to hold both dimensions of one dependency outside a gate,
// each because its job is to describe or produce content for both dimensions
// in a single build. Every entry must be exercised -- a stale one would
// silently license a real cross-dimension edge.
const DIMENSION_HUBS: [(&str, &str); 2] = [
    (
        "acacia-build",
        "the bake tool packs projects of either dimension, so its authoring \
         registry links every engine package's descriptor schema at once",
    ),
    (
        "acacia-editor-manifest",
        "an editor manifest enumerates both dimensions' engine packages; the \
         editor is never a single-dimension build",
    ),
];

#[test]
fn dimension_gates_forward_only_their_own_dimension() {
    let metadata = metadata();
    let commitments = dimension_commitments(metadata);
    let mut offenders = Vec::new();
    for package in workspace_packages(metadata) {
        let name = package.name.as_ref();
        for activation in dimension_activations(package) {
            let Guard::Feature(feature) = &activation.guard else {
                continue;
            };
            let Some(gate) = gate_dimension(feature) else {
                continue;
            };
            if gate != activation.dimension {
                offenders.push(format!(
                    "{name} -> {} -> {} (enabled by feature `{feature}`)",
                    activation.dependency,
                    activation.dimension.gate()
                ));
            }
        }
        for dimension in Dimension::ALL {
            let Some(entries) = package.features.get(dimension.gate()) else {
                continue;
            };
            for entry in entries {
                let Some(optional) = entry.strip_prefix("dep:") else {
                    continue;
                };
                if commitments.get(optional) == Some(&BTreeSet::from([dimension.other()])) {
                    offenders.push(format!(
                        "{name} -> {optional} -> dep: entry of feature `{}` links a crate \
                         committed to {}",
                        dimension.gate(),
                        dimension.other().gate()
                    ));
                }
            }
        }
    }
    offenders.sort();
    assert!(
        offenders.is_empty(),
        "a dimension gate must forward only its own dimension, found: {}",
        offenders.join("; ")
    );
}

#[test]
fn only_designated_hubs_enable_both_dimensions() {
    let metadata = metadata();
    let hubs: BTreeSet<&str> = DIMENSION_HUBS.iter().map(|(hub, _)| *hub).collect();
    let mut offenders = Vec::new();
    let mut exercised: BTreeSet<&str> = BTreeSet::new();
    for package in workspace_packages(metadata) {
        let name = package.name.as_ref();
        let mut unguarded: BTreeMap<String, BTreeMap<Dimension, Vec<Guard>>> = BTreeMap::new();
        for activation in dimension_activations(package) {
            if activation.guard.guards(activation.dimension) {
                continue;
            }
            unguarded
                .entry(activation.dependency)
                .or_default()
                .entry(activation.dimension)
                .or_default()
                .push(activation.guard);
        }
        for (dependency, dimensions) in unguarded {
            if dimensions.len() < 2 {
                continue;
            }
            if hubs.contains(name) {
                exercised.insert(name);
                continue;
            }
            let detail = dimensions
                .iter()
                .map(|(dimension, guards)| {
                    let guards: Vec<String> = guards.iter().map(Guard::describe).collect();
                    format!("{} via {}", dimension.gate(), guards.join(" + "))
                })
                .collect::<Vec<_>>()
                .join(", ");
            offenders.push(format!("{name} -> {dependency} -> {detail}"));
        }
    }
    offenders.sort();
    assert!(
        offenders.is_empty(),
        "only a designated dimension hub may enable both dimensions of one dependency outside \
         its own gate, found: {}",
        offenders.join("; ")
    );
    for (hub, rationale) in DIMENSION_HUBS {
        assert!(
            exercised.contains(hub),
            "{hub} no longer enables both dimensions of any dependency -- drop it from \
             DIMENSION_HUBS instead of leaving the exemption (\"{rationale}\") standing"
        );
    }
}

#[test]
fn shared_navigation_crate_does_not_select_a_world_dimension() {
    let metadata = metadata();
    let packages: BTreeMap<&str, &Package> = workspace_packages(metadata)
        .into_iter()
        .map(|package| (package.name.as_ref(), package))
        .collect();
    let navigation = packages["acacia-navigation"];
    assert!(
        dimension_activations(navigation).is_empty(),
        "acacia-navigation must leave dimension selection to its 2D/3D runtime gates"
    );

    let leaked_defaults = navigation
        .dependencies
        .iter()
        .filter(|dependency| dependency.kind != DependencyKind::Development)
        .filter(|dependency| dependency.uses_default_features)
        .filter_map(|dependency| packages.get(dependency.name.as_str()))
        .flat_map(|dependency| default_dimensions(dependency))
        .collect::<BTreeSet<_>>();
    assert!(
        leaked_defaults.is_empty(),
        "acacia-navigation dependencies enabled dimensions by default: {leaked_defaults:?}"
    );
}

#[test]
fn dimension_owned_crates_exclude_the_other_dimension() {
    let metadata = metadata();
    let commitments = dimension_commitments(metadata);
    let packages: BTreeMap<&str, &Package> = workspace_packages(metadata)
        .into_iter()
        .map(|package| (package.name.as_ref(), package))
        .collect();
    let mut offenders = Vec::new();
    for package in workspace_packages(metadata) {
        let name = package.name.as_ref();
        let owned = match commitments.get(name) {
            Some(dimensions) if dimensions.len() == 1 => {
                *dimensions.iter().next().expect("length checked above")
            }
            _ => continue,
        };
        let other = BTreeSet::from([owned.other()]);
        for dependency in &package.dependencies {
            if dependency.kind == DependencyKind::Development {
                continue;
            }
            let Some(target) = packages.get(dependency.name.as_str()) else {
                continue;
            };
            if commitments.get(dependency.name.as_str()) == Some(&other) {
                offenders.push(format!(
                    "{name} ({}) -> {} -> that crate is committed to {}",
                    owned.gate(),
                    dependency.name,
                    owned.other().gate()
                ));
                continue;
            }
            if dependency.uses_default_features
                && default_dimensions(target).contains(&owned.other())
            {
                offenders.push(format!(
                    "{name} ({}) -> {} -> its default features enable {}, narrow the \
                     dependency with default-features = false",
                    owned.gate(),
                    dependency.name,
                    owned.other().gate()
                ));
            }
        }
    }
    offenders.sort();
    assert!(
        offenders.is_empty(),
        "a dimension-owned crate must not pull the other dimension into its graph, found: {}",
        offenders.join("; ")
    );
}
