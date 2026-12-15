use super::*;
use crate::cargo_workspace::{FeatureSelection, implicit_features};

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

/// True for a feature that builds a crate for its own tests (`test-support`,
/// `test-fixtures`), which no shipped game turns on.
fn is_test_feature(feature: &str) -> bool {
    feature.starts_with("test-")
}

/// Flags every tooling-domain feature a game build of `roots` turns on. A
/// root's other features, its optional dependencies among them, are the
/// options a game selects, so the resolution turns them all on; a tooling or
/// test feature of a root belongs to a tooling or test build of it. The
/// workspace resolves that build the way Cargo does with every tooling feature
/// withheld, so each one is reported where it is turned on and not again for
/// what it would turn on. Every first-party edge of a resolved crate, on or
/// not, still has its own feature payload checked.
pub(crate) fn edge_feature_purity_mismatches(
    workspace: &CargoWorkspace,
    roots: &[&str],
) -> Result<Vec<String>, CargoWorkspaceError> {
    let mut selection = FeatureSelection::default();
    for &root in roots {
        let manifest = workspace
            .member(root)
            .ok_or_else(|| CargoWorkspaceError::UnknownMember { name: root.to_owned() })?;
        selection.features.extend(
            manifest
                .features
                .keys()
                .map(String::as_str)
                .chain(implicit_features(manifest))
                .filter(|feature| !is_tooling_feature(feature) && !is_test_feature(feature))
                .map(|feature| format!("{root}/{feature}")),
        );
    }
    let mut mismatches = BTreeSet::new();
    for (name, features) in workspace.linked_crates(roots, &selection, is_tooling_feature)? {
        let manifest = workspace
            .member(&name)
            .expect("the workspace resolves only its own members");
        let first_party = |key: &str| {
            manifest
                .dependencies
                .get(key)
                .is_some_and(|dependency| workspace.edge_target(dependency).is_some())
        };
        for feature in &features {
            for value in manifest.features.get(feature).into_iter().flatten() {
                if let Some((key, forwarded)) = value.split_once('/') {
                    let key = key.strip_suffix('?').unwrap_or(key);
                    if is_tooling_feature(forwarded) && first_party(key) {
                        mismatches.insert(format!(
                            "game-linkable crate {name} enables tooling feature {forwarded} on first-party dependency {key} through its feature {feature}"
                        ));
                    }
                } else if !value.starts_with("dep:") && is_tooling_feature(value) {
                    mismatches.insert(format!(
                        "game-linkable crate {name} turns on its own tooling feature {value} through its feature {feature}"
                    ));
                }
            }
        }
        for (key, dependency) in &manifest.dependencies {
            if !first_party(key) {
                continue;
            }
            for feature in dependency.features.iter().filter(|feature| is_tooling_feature(feature)) {
                mismatches.insert(format!(
                    "game-linkable crate {name} enables tooling feature {feature} on first-party dependency {key}"
                ));
            }
        }
    }
    Ok(mismatches.into_iter().collect())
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
/// Build-dependency edges are exempt: the resolution follows only
/// `[dependencies]` and `[target.*.dependencies]`, never
/// `[build-dependencies]`. The workspace pins `resolver = "3"`, under which, as
/// under "2", cargo resolves the build graph's features independently of the
/// target graph, so a build tool's features cannot unify into the shipped game.
/// [`verify_build_dependency_isolation`] re-checks that pin so the exemption
/// cannot silently rot. Dev-dependencies are likewise invisible (they never
/// build into a dependent) — which is exactly why moving the incident edge
/// into dev-dependencies fixed it.
pub(crate) fn edge_feature_purity_contract_report(root: &Path) -> Result<EnginePackageContextReport, FeatureSyncError> {
    let mut mismatches = Vec::new();
    verify_build_dependency_isolation(root, &mut mismatches)?;
    let workspace = CargoWorkspace::read(root)?;
    mismatches.extend(edge_feature_purity_mismatches(&workspace, GAME_LINKABLE_ROOTS)?);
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
fn verify_build_dependency_isolation(root: &Path, mismatches: &mut Vec<String>) -> Result<(), CargoWorkspaceError> {
    let manifest_path = root.join("Cargo.toml");
    let text = std::fs::read_to_string(&manifest_path).map_err(|source| CargoWorkspaceError::ReadManifest {
        path: manifest_path.clone(),
        source,
    })?;
    let manifest = toml::from_str::<toml::Value>(&text).map_err(|source| CargoWorkspaceError::ParseManifest {
        path: manifest_path.clone(),
        source,
    })?;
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
