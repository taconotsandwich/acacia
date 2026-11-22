use super::*;

/// The one bare tooling feature name a game-linkable edge must never enable.
/// The predicates below widen it to the `<domain>-authoring` family; keeping a
/// single literal here means the rule stays a dumb const plus two string
/// checks, with no config surface or allowlist to drift.
const AUTHORING_FEATURE: &str = "authoring";

/// True for the authoring lane: the bare `authoring` capability or any
/// `<domain>-authoring` sibling (e.g. `shader-authoring`). These compile
/// asset-producer / TOML-writer machinery a shipped player never runs.
fn is_authoring_feature(feature: &str) -> bool {
    feature == AUTHORING_FEATURE || feature.ends_with("-authoring")
}

/// True for editor-only features: anything an `editor` prefix marks as editor
/// surface (e.g. `editor`, `editor-runtime`).
fn is_editor_feature(feature: &str) -> bool {
    feature.starts_with("editor")
}

/// A feature is tooling-domain — illegal on a game-linkable dependency edge —
/// when it is either an authoring or an editor feature. Cargo unifies features
/// per crate across the whole build graph, so a single edge enabling one of
/// these anywhere in a game's dependency closure links that tooling machinery
/// into every shipped player. The real incident: `acacia-vfx` once enabled
/// `acacia-node/authoring` as a normal dependency, dragging the TOML authoring
/// parser into every player graph; it passed every ownership contract and was
/// caught only by hand (the fix moved the edge to dev-dependencies).
pub(crate) fn is_tooling_feature(feature: &str) -> bool {
    is_authoring_feature(feature) || is_editor_feature(feature)
}

/// A workspace crate as the edge-feature-purity walk sees it: its display name
/// and its first-party dependency edges under `crates/`.
pub(crate) struct GraphNode {
    pub(crate) name: String,
    pub(crate) edges: Vec<GraphEdge>,
}

/// One first-party dependency edge and the features the consumer enables on it.
pub(crate) struct GraphEdge {
    /// Graph key (workspace directory) the edge resolves to, used for closure
    /// traversal so a renamed entry (e.g. `acacia-cloth-runtime`) still reaches
    /// the real crate (`acacia-cloth`).
    pub(crate) target: String,
    /// Dependency name as declared on the edge, named in violation text.
    pub(crate) name: String,
    /// Whether Cargo activates this dependency only through a feature.
    pub(crate) optional: bool,
    /// Features the consumer enables on the edge (optional edges included).
    pub(crate) features: Vec<String>,
}

/// Projects a manifest's read dependency table into the graph's first-party
/// edges: path dependencies under `crates/` become edges; registry and vendored
/// third-party dependencies are dropped. Optional edges are kept — unlike the
/// ownership contract, this payload check does not exempt them: an optional edge
/// can still be switched on by a package selection and would then unify its
/// features into the game.
pub(crate) fn first_party_edges(
    crates: &Path,
    dependencies: &BTreeMap<String, CargoDependencyInfo>,
) -> Result<Vec<GraphEdge>, String> {
    let mut edges = Vec::new();
    for (name, info) in dependencies {
        let Some(path) = &info.path else {
            continue;
        };
        let manifest = path
            .canonicalize()
            .map_err(|err| format!("resolve {}: {err}", path.display()))?;
        let Some(directory) = manifest.parent() else {
            continue;
        };
        if directory.parent() != Some(crates) {
            continue;
        }
        let target = directory
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        edges.push(GraphEdge {
            target,
            name: name.clone(),
            optional: info.optional,
            features: info.features.clone(),
        });
    }
    Ok(edges)
}

/// Every direct first-party dependency of a game-linkable root represents a
/// selectable engine package, so the walk considers those entry points even
/// when Cargo declares them optional. Once inside a selected package, only
/// non-optional dependencies extend its active graph; dormant transitive
/// optional dependencies cannot contribute their own downstream edges.
fn should_traverse_edge(source: &str, roots: &[&str], edge: &GraphEdge) -> bool {
    !edge.optional || roots.contains(&source)
}

/// Flags every first-party dependency edge whose consumer sits inside the
/// game-linkable dependency closure of `roots` and enables a tooling-domain
/// feature. Direct optional edges from a root are selectable package entry
/// points; transitive optional edges remain outside the closure. Every edge on
/// an in-closure source still has its own feature payload checked.
pub(crate) fn edge_feature_purity_mismatches(
    graph: &BTreeMap<String, GraphNode>,
    roots: &[&str],
) -> Vec<String> {
    let mut in_closure = BTreeSet::<String>::new();
    let mut stack = roots
        .iter()
        .map(|root| root.to_string())
        .collect::<Vec<_>>();
    while let Some(crate_id) = stack.pop() {
        if !in_closure.insert(crate_id.clone()) {
            continue;
        }
        let Some(node) = graph.get(&crate_id) else {
            continue;
        };
        for edge in &node.edges {
            if should_traverse_edge(&crate_id, roots, edge) {
                stack.push(edge.target.clone());
            }
        }
    }

    let mut mismatches = Vec::new();
    for crate_id in &in_closure {
        let Some(node) = graph.get(crate_id) else {
            continue;
        };
        for edge in &node.edges {
            for feature in &edge.features {
                if is_tooling_feature(feature) {
                    mismatches.push(format!(
                        "game-linkable crate {} enables tooling feature {feature} on first-party dependency {}",
                        node.name, edge.name
                    ));
                }
            }
        }
    }
    mismatches
}

/// The two roots cargo links into a shipped game: the runtime staticlib/bin and
/// the `acacia` facade a native-plugin game compiles against.
const GAME_LINKABLE_ROOTS: &[&str] = &["acacia-runtime", "acacia"];

/// Edge-feature purity: no crate reachable from a game-linkable root may enable
/// a tooling-domain feature (see [`is_tooling_feature`]) on a first-party
/// dependency edge. This closes the gap the ownership contracts leave open —
/// they police which crate an edge pulls in, never which features it turns on,
/// so a `features = ["authoring"]` array rode into shipped players unchecked.
///
/// Build-dependency edges are exempt: the walk reads only `[dependencies]` and
/// `[target.*.dependencies]`, never `[build-dependencies]`. The workspace pins
/// `resolver = "3"`, under which, as under "2", cargo resolves the build
/// graph's features independently of the target graph, so a build tool's
/// features cannot unify into the shipped game. [`verify_build_dependency_isolation`] re-checks that
/// pin so the exemption cannot silently rot. Dev-dependencies are likewise
/// invisible (the reader never returns them, and they never propagate) — which
/// is exactly why moving the incident edge into dev-dependencies fixed it.
pub(crate) fn edge_feature_purity_contract_report(
    root: &Path,
) -> Result<EnginePackageContextReport, String> {
    let mut mismatches = Vec::new();
    verify_build_dependency_isolation(root, &mut mismatches)?;
    let graph = read_game_linkable_graph(root)?;
    mismatches.extend(edge_feature_purity_mismatches(&graph, GAME_LINKABLE_ROOTS));
    Ok(EnginePackageContextReport {
        name: "edge-feature-purity",
        manifest: root.join("crates"),
        mismatches,
    })
}

/// Re-checks the resolver assumption the build-dependency exemption rests on:
/// resolver 2 or 3, which share the same feature resolution. Under resolver 1
/// a build dependency's features unify into the normal graph, so a build tool
/// enabling `authoring` would leak into the game and the exemption would be
/// unsound; a downgrade must fail this contract.
fn verify_build_dependency_isolation(
    root: &Path,
    mismatches: &mut Vec<String>,
) -> Result<(), String> {
    let manifest_path = root.join("Cargo.toml");
    let text = std::fs::read_to_string(&manifest_path)
        .map_err(|err| format!("read {}: {err}", manifest_path.display()))?;
    let manifest = toml::from_str::<toml::Value>(&text)
        .map_err(|err| format!("parse {}: {err}", manifest_path.display()))?;
    let resolver = manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("resolver"))
        .and_then(toml::Value::as_str);
    if !matches!(resolver, Some("2" | "3")) {
        mismatches.push(format!(
            "workspace root {} must declare resolver = \"2\" or \"3\" so build-dependency features stay out of the game graph; found {resolver:?}",
            manifest_path.display()
        ));
    }
    Ok(())
}

/// Reads every crate reachable from the game-linkable roots through first-party
/// `[dependencies]`/`[target.*.dependencies]` edges into the graph the purity
/// check walks. Direct root dependencies are selectable package entry points;
/// below those roots, dormant optional dependencies are not traversed. Only
/// reachable crates are read, so tooling crates outside the game graph never
/// enter the model.
fn read_game_linkable_graph(root: &Path) -> Result<BTreeMap<String, GraphNode>, String> {
    let crates = root
        .join("crates")
        .canonicalize()
        .map_err(|err| format!("resolve {}/crates: {err}", root.display()))?;
    let mut graph = BTreeMap::<String, GraphNode>::new();
    let mut stack = GAME_LINKABLE_ROOTS
        .iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>();
    while let Some(crate_id) = stack.pop() {
        if graph.contains_key(&crate_id) {
            continue;
        }
        let manifest_path = crates.join(&crate_id).join("Cargo.toml");
        let text = std::fs::read_to_string(&manifest_path)
            .map_err(|err| format!("read {}: {err}", manifest_path.display()))?;
        let manifest = toml::from_str::<toml::Value>(&text)
            .map_err(|err| format!("parse {}: {err}", manifest_path.display()))?;
        let name = manifest
            .get("package")
            .and_then(|package| package.get("name"))
            .and_then(toml::Value::as_str)
            .unwrap_or(crate_id.as_str())
            .to_string();
        let dependencies = read_cargo_dependencies(&manifest_path, &manifest)?;
        let edges = first_party_edges(&crates, &dependencies)?;
        for edge in &edges {
            if should_traverse_edge(&crate_id, GAME_LINKABLE_ROOTS, edge) {
                stack.push(edge.target.clone());
            }
        }
        graph.insert(crate_id, GraphNode { name, edges });
    }
    Ok(graph)
}
