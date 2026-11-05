mod dimension_hubs;
mod dimension_taxonomy;
mod workspace_graph;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};

use cargo_metadata::{DependencyKind, Package};

use dimension_hubs::DIMENSION_HUBS;
use dimension_taxonomy::{
    Dimension, Guard, default_dimensions, dimension_activations, dimension_commitments,
    gate_dimension,
};
use workspace_graph::{
    describe, is_first_party, is_rapier, metadata, name_index, node_index, non_dev_closure,
    workspace_member, workspace_packages,
};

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
fn ui_api_depends_only_on_shared_descriptors() {
    let metadata = metadata();
    let nodes = node_index(metadata);
    let names = name_index(metadata);
    let root = workspace_member(metadata, "acacia-ui-api");
    let closure = non_dev_closure(&root, &nodes, &names);
    let offenders: BTreeMap<String, Vec<String>> = closure
        .into_iter()
        .filter(|(name, _)| is_first_party(name) && name != "acacia-api-desc")
        .collect();
    assert!(
        offenders.is_empty(),
        "acacia-ui-api may share acacia-api-desc identities but must stay free of \
         other first-party dependencies, found: {}",
        describe(&offenders)
    );
}

#[test]
fn ui_controls_has_no_runtime_dependencies() {
    let metadata = metadata();
    let root = workspace_member(metadata, "acacia-ui-controls");
    let package = metadata
        .packages
        .iter()
        .find(|package| package.id == root)
        .expect("acacia-ui-controls should appear in cargo metadata");
    let deps: BTreeSet<&str> = package
        .dependencies
        .iter()
        .filter(|dep| dep.kind != DependencyKind::Development)
        .map(|dep| dep.name.as_str())
        .collect();
    assert!(
        deps.is_empty(),
        "acacia-ui-controls must keep its shared widget math free of runtime and build \
         dependencies, including optional and target-specific declarations, found: {deps:?}"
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

/// Zones are consumed by render and audio, so the zone core must not reach
/// either of them, nor physics: a zone is not a physics trigger.
#[test]
fn zone_core_excludes_render_audio_and_physics() {
    let metadata = metadata();
    let nodes = node_index(metadata);
    let names = name_index(metadata);
    let root = workspace_member(metadata, "acacia-zone");
    let closure = non_dev_closure(&root, &nodes, &names);
    let offenders: BTreeMap<String, Vec<String>> = closure
        .into_iter()
        .filter(|(name, _)| zone_core_forbids(name))
        .collect();
    assert!(
        offenders.is_empty(),
        "acacia-zone must stay free of render, audio and physics crates, found: {}",
        describe(&offenders)
    );
}

fn zone_core_forbids(name: &str) -> bool {
    const FIRST_PARTY: [&str; 10] = [
        "acacia-audio",
        "acacia-gpu",
        "acacia-light",
        "acacia-material",
        "acacia-physics",
        "acacia-post",
        "acacia-render",
        "acacia-rhi",
        "acacia-shader",
        "acacia-vfx",
    ];
    const THIRD_PARTY: [&str; 7] = ["ash", "cpal", "metal", "naga", "parry2d", "parry3d", "wgpu"];
    FIRST_PARTY.iter().any(|prefix| name.starts_with(prefix))
        || THIRD_PARTY.contains(&name)
        || is_rapier(name)
}

#[test]
fn runtime_facing_crates_exclude_the_editor() {
    let metadata = metadata();
    let nodes = node_index(metadata);
    let names = name_index(metadata);
    let forbidden_editor_crates = ["acacia-editor", "acacia-editor-host", "acacia-editor-app"];
    for crate_name in [
        "acacia",
        "acacia-runtime",
        "acacia-run",
        "acacia-app",
        "acacia-boot",
        "acacia-boot-linkcheck",
        "acacia-node",
        "acacia-render",
        "acacia-render3d",
        "acacia-ui",
    ] {
        let root = workspace_member(metadata, crate_name);
        let package = metadata
            .packages
            .iter()
            .find(|package| package.id == root)
            .unwrap_or_else(|| panic!("{crate_name} should appear in cargo metadata"));

        // Package declarations include inactive optional dependencies omitted from the closure.
        let direct_editor_dependencies = package
            .dependencies
            .iter()
            .filter(|dependency| {
                dependency.kind != DependencyKind::Development
                    && forbidden_editor_crates.contains(&dependency.name.as_str())
            })
            .map(|dependency| dependency.name.as_str())
            .collect::<BTreeSet<_>>();
        assert!(
            direct_editor_dependencies.is_empty(),
            "{crate_name} must not directly declare non-dev editor dependencies, found: \
             {direct_editor_dependencies:?}"
        );

        let closure = non_dev_closure(&root, &nodes, &names);
        for forbidden in forbidden_editor_crates {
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
fn nothing_depends_on_the_editor_app() {
    let metadata = metadata();
    let nodes = node_index(metadata);
    let names = name_index(metadata);
    let mut offenders = Vec::new();
    for id in &metadata.workspace_members {
        let name = names.get(id).cloned().unwrap_or_default();
        if name == "acacia-editor-app" {
            continue;
        }
        let closure = non_dev_closure(id, &nodes, &names);
        if let Some(path) = closure.get("acacia-editor-app") {
            offenders.push(format!("{name} (via {})", path.join(" -> ")));
        }
    }
    assert!(
        offenders.is_empty(),
        "acacia-editor-app must be a leaf that nothing depends on, found: {}",
        offenders.join(", ")
    );
}

#[test]
fn editor_host_is_frontend_neutral() {
    fn is_declared_frontend_dependency(name: &str) -> bool {
        name == "slint"
            || name.starts_with("slint-")
            || name.starts_with("i-slint-")
            || matches!(
                name,
                "winit"
                    | "acacia-winit"
                    | "skia-safe"
                    | "skia-bindings"
                    | "femtovg"
                    | "acacia-editor-app"
            )
    }

    fn frontend_identifiers(source: &str) -> Result<BTreeSet<String>, syn::Error> {
        fn scan<'a>(
            mut cursor: syn::buffer::Cursor<'a>,
            identifiers: &mut BTreeSet<String>,
        ) -> syn::buffer::Cursor<'a> {
            while !cursor.eof() {
                if let Some((identifier, next)) = cursor.ident() {
                    let identifier = identifier.to_string();
                    if matches!(identifier.as_str(), "slint" | "winit" | "acacia_winit") {
                        identifiers.insert(identifier);
                    }
                    cursor = next;
                } else if let Some((inside, _, _, next)) = cursor.any_group() {
                    scan(inside, identifiers);
                    cursor = next;
                } else {
                    cursor = cursor
                        .token_tree()
                        .expect("a non-EOF cursor should contain a token")
                        .1;
                }
            }
            cursor
        }

        let parser = |input: syn::parse::ParseStream<'_>| {
            input.step(|cursor| {
                let mut identifiers = BTreeSet::new();
                let rest = scan(*cursor, &mut identifiers);
                Ok((identifiers, rest))
            })
        };
        syn::parse::Parser::parse_str(parser, source)
    }

    assert!(is_declared_frontend_dependency("acacia-winit"));
    assert!(is_declared_frontend_dependency("slint-build"));
    assert!(
        frontend_identifiers("acacia_winit")
            .expect("frontend classifier fixture should tokenize")
            .contains("acacia_winit")
    );

    let metadata = metadata();
    let nodes = node_index(metadata);
    let names = name_index(metadata);
    let root = workspace_member(metadata, "acacia-editor-host");
    let runtime_root = workspace_member(metadata, "acacia-runtime");
    let host = metadata
        .packages
        .iter()
        .find(|package| package.id == root)
        .expect("acacia-editor-host should appear in cargo metadata");
    let runtime = metadata
        .packages
        .iter()
        .find(|package| package.id == runtime_root)
        .expect("acacia-runtime should appear in cargo metadata");

    let direct_frontend_dependencies = host
        .dependencies
        .iter()
        .filter(|dependency| is_declared_frontend_dependency(&dependency.name))
        .map(|dependency| dependency.name.as_str())
        .collect::<BTreeSet<_>>();
    assert!(
        direct_frontend_dependencies.is_empty(),
        "acacia-editor-host must not directly declare frontend dependencies, found: \
         {direct_frontend_dependencies:?}"
    );

    let mut runtime_winit_features = BTreeSet::new();
    loop {
        let mut changed = false;
        for (feature, entries) in &runtime.features {
            let reaches_winit = entries.iter().any(|entry| {
                entry == "dep:acacia-winit"
                    || (runtime.features.contains_key(entry)
                        && runtime_winit_features.contains(entry))
            });
            if reaches_winit {
                changed |= runtime_winit_features.insert(feature.clone());
            }
        }
        if !changed {
            break;
        }
    }
    assert!(
        runtime_winit_features.contains("internal-window"),
        "runtime winit feature analysis must reach the direct dependency activation"
    );

    let mut winit_feature_selections = BTreeSet::new();
    for dependency in host
        .dependencies
        .iter()
        .filter(|dependency| dependency.name == "acacia-runtime")
    {
        let selected_features = dependency
            .features
            .iter()
            .map(String::as_str)
            .chain(dependency.uses_default_features.then_some("default"));
        for feature in selected_features {
            if runtime_winit_features.contains(feature) {
                winit_feature_selections.insert(format!(
                    "direct acacia-runtime dependency selects `{feature}`"
                ));
            }
        }
    }
    for (host_feature, entries) in &host.features {
        for entry in entries {
            let Some((dependency, runtime_feature)) = entry.split_once('/') else {
                continue;
            };
            let dependency = dependency.strip_suffix('?').unwrap_or(dependency);
            if dependency == "acacia-runtime" && runtime_winit_features.contains(runtime_feature) {
                winit_feature_selections
                    .insert(format!("host feature `{host_feature}` forwards `{entry}`"));
            }
        }
    }
    assert!(
        winit_feature_selections.is_empty(),
        "acacia-editor-host must not select acacia-runtime features that enable winit, found: \
         {winit_feature_selections:?}"
    );

    let source_root = host
        .manifest_path
        .as_std_path()
        .parent()
        .expect("acacia-editor-host manifest should have a parent")
        .join("src");
    let mut directories = vec![source_root];
    let mut source_violations = Vec::new();
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("read {}: {error}", directory.display()))
        {
            let path = entry
                .unwrap_or_else(|error| panic!("read entry in {}: {error}", directory.display()))
                .path();
            if path.is_dir() {
                directories.push(path);
            } else if path.extension().and_then(|extension| extension.to_str()) == Some("rs") {
                let source = fs::read_to_string(&path)
                    .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
                let identifiers = frontend_identifiers(&source)
                    .unwrap_or_else(|error| panic!("tokenize {}: {error}", path.display()));
                source_violations.extend(identifiers.into_iter().map(|identifier| {
                    format!(
                        "{} contains frontend identifier `{identifier}`",
                        path.display()
                    )
                }));
            }
        }
    }
    source_violations.sort();
    assert!(
        source_violations.is_empty(),
        "acacia-editor-host Rust source must stay free of Slint, winit, and acacia_winit \
         identifiers:\n{}",
        source_violations.join("\n")
    );

    let closure = non_dev_closure(&root, &nodes, &names);

    // Cargo's workspace-wide resolve unions features, so this closure pins Slint's renderer
    // stack and acacia-editor-app. It deliberately excludes winit and acacia-winit here:
    // workspace-unified shared-runtime features can inject both when the host requests neither.
    let offenders: BTreeMap<String, Vec<String>> = closure
        .into_iter()
        .filter(|(name, _)| {
            !matches!(name.as_str(), "winit" | "acacia-winit")
                && is_declared_frontend_dependency(name)
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "acacia-editor-host must stay frontend-neutral and free of acacia-editor-app, found: {}",
        describe(&offenders)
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
fn navigation_core_crate_does_not_select_a_world_dimension() {
    let metadata = metadata();
    let packages: BTreeMap<&str, &Package> = workspace_packages(metadata)
        .into_iter()
        .map(|package| (package.name.as_ref(), package))
        .collect();
    let navigation = packages["acacia-navigation-core"];
    assert!(
        dimension_activations(navigation).is_empty(),
        "acacia-navigation-core must leave dimension selection to its 2D/3D runtime gates"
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
        "acacia-navigation-core dependencies enabled dimensions by default: {leaked_defaults:?}"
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
