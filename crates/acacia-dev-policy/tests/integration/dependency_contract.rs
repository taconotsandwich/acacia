mod boundaries;
mod dimension_hubs;
mod dimension_taxonomy;
mod dimensions;
mod workspace_graph;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};

use cargo_metadata::DependencyKind;

use workspace_graph::{
    describe, is_first_party, is_rapier, metadata, name_index, node_index, non_dev_closure, workspace_member,
};

#[test]
fn api_desc_has_no_first_party_dependencies() {
    let metadata = metadata();
    let nodes = node_index(metadata);
    let names = name_index(metadata);
    let root = workspace_member(metadata, "acacia-api-desc");
    let closure = non_dev_closure(&root, &nodes, &names);
    let offenders: BTreeMap<String, Vec<String>> =
        closure.into_iter().filter(|(name, _)| is_first_party(name)).collect();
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
    let package = metadata
        .packages
        .iter()
        .find(|package| package.id == root)
        .expect("acacia-ui-api package in metadata");
    let direct_required: BTreeSet<&str> = package
        .dependencies
        .iter()
        .filter(|dep| dep.kind != DependencyKind::Development && !dep.optional && is_first_party(&dep.name))
        .map(|dep| dep.name.as_str())
        .collect();
    let allowed_direct_required = BTreeSet::from([
        "acacia-api-desc",
        "acacia-core",
        "acacia-curve",
        "acacia-events",
        "acacia-value",
    ]);
    assert_eq!(
        direct_required, allowed_direct_required,
        "acacia-ui-api unconditional first-party dependencies drifted"
    );
    let direct_optional: BTreeSet<&str> = package
        .dependencies
        .iter()
        .filter(|dep| dep.kind != DependencyKind::Development && dep.optional && is_first_party(&dep.name))
        .map(|dep| dep.name.as_str())
        .collect();
    assert_eq!(
        direct_optional,
        BTreeSet::from(["acacia-ecs"]),
        "acacia-ui-api optional first-party dependencies drifted"
    );

    let allowed_closure = BTreeSet::from([
        "acacia-api-desc",
        "acacia-binary",
        "acacia-core",
        "acacia-curve",
        "acacia-derive",
        "acacia-ecs",
        "acacia-events",
        "acacia-profiler",
        "acacia-reflect",
        "acacia-value",
    ]);
    let closure = non_dev_closure(&root, &nodes, &names);
    let offenders: BTreeMap<String, Vec<String>> = closure
        .into_iter()
        .filter(|(name, _)| is_first_party(name) && !allowed_closure.contains(name.as_str()))
        .collect();
    assert!(
        offenders.is_empty(),
        "acacia-ui-api must depend only on shared descriptor and leaf contract crates, found: {}",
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
        let offenders: BTreeMap<String, Vec<String>> =
            closure.into_iter().filter(|(name, _)| is_rapier(name)).collect();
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

#[test]
fn zone_editor_excludes_render_gizmos_and_audio() {
    const FORBIDDEN_PREFIXES: [&str; 6] = [
        "acacia-audio",
        "acacia-environment",
        "acacia-gizmos",
        "acacia-material",
        "acacia-post",
        "acacia-render",
    ];
    let metadata = metadata();
    let root = workspace_member(metadata, "acacia-zone-editor");
    let package = metadata
        .packages
        .iter()
        .find(|package| package.id == root)
        .expect("acacia-zone-editor should appear in cargo metadata");
    let offenders: Vec<&str> = package
        .dependencies
        .iter()
        .map(|dependency| dependency.name.as_str())
        .filter(|name| FORBIDDEN_PREFIXES.iter().any(|prefix| name.starts_with(prefix)))
        .collect();
    assert!(
        offenders.is_empty(),
        "acacia-zone-editor must not declare render, gizmos, post, material, environment or audio \
         dependencies, found: {offenders:?}"
    );
}

#[test]
fn zone_geometry_dependencies_use_minimal_pinned_point_queries() {
    let metadata = metadata();
    let root = workspace_member(metadata, "acacia-zone");
    let zone = metadata
        .packages
        .iter()
        .find(|package| package.id == root)
        .expect("acacia-zone should appear in cargo metadata");
    for name in ["parry2d", "parry3d"] {
        let dependency = zone
            .dependencies
            .iter()
            .find(|dependency| dependency.name == name && dependency.kind == DependencyKind::Normal)
            .unwrap_or_else(|| panic!("acacia-zone must declare {name} for point queries"));
        assert!(dependency.optional, "{name} must be dimension-selected");
        assert!(
            !dependency.uses_default_features,
            "{name} must not enable its default geometry features"
        );
        assert_eq!(dependency.req.to_string(), "=0.31.1", "{name} pin");
        let features = dependency.features.iter().map(String::as_str).collect::<BTreeSet<_>>();
        assert_eq!(
            features,
            BTreeSet::from(["alloc", "required-features"]),
            "{name} must keep point queries free of std, spade, serde and parallel features"
        );
    }
}

fn zone_core_forbids(name: &str) -> bool {
    // The shared callback ABI carries no audio backend or implementation.
    if name == "acacia-audio-plugin-api" {
        return false;
    }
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
    const THIRD_PARTY: [&str; 5] = ["ash", "cpal", "metal", "naga", "wgpu"];
    FIRST_PARTY.iter().any(|prefix| name.starts_with(prefix)) || THIRD_PARTY.contains(&name) || is_rapier(name)
}

#[test]
fn audio_plugin_abi_has_no_production_dependencies() {
    let metadata = metadata();
    let root = workspace_member(metadata, "acacia-audio-plugin-api");
    let package = metadata.packages.iter().find(|package| package.id == root).unwrap();
    let dependencies = package
        .dependencies
        .iter()
        .filter(|dependency| dependency.kind != DependencyKind::Development)
        .map(|dependency| dependency.name.as_str())
        .collect::<Vec<_>>();
    assert!(
        dependencies.is_empty(),
        "shared callback ABI must stay dependency-free: {dependencies:?}"
    );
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
        "acacia-ui-mount",
        "acacia-ui-script",
        "acacia-ui-draw",
        "acacia-ui-input",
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
                panic!("{crate_name} must not depend on {forbidden}: {}", path.join(" -> "));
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
                "winit" | "acacia-winit" | "skia-safe" | "skia-bindings" | "femtovg" | "acacia-editor-app"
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
                    cursor = cursor.token_tree().expect("a non-EOF cursor should contain a token").1;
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
                    || (runtime.features.contains_key(entry) && runtime_winit_features.contains(entry))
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
                winit_feature_selections.insert(format!("direct acacia-runtime dependency selects `{feature}`"));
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
                winit_feature_selections.insert(format!("host feature `{host_feature}` forwards `{entry}`"));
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
        for entry in fs::read_dir(&directory).unwrap_or_else(|error| panic!("read {}: {error}", directory.display())) {
            let path = entry
                .unwrap_or_else(|error| panic!("read entry in {}: {error}", directory.display()))
                .path();
            if path.is_dir() {
                directories.push(path);
            } else if path.extension().and_then(|extension| extension.to_str()) == Some("rs") {
                let source =
                    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
                let identifiers = frontend_identifiers(&source)
                    .unwrap_or_else(|error| panic!("tokenize {}: {error}", path.display()));
                source_violations.extend(
                    identifiers
                        .into_iter()
                        .map(|identifier| format!("{} contains frontend identifier `{identifier}`", path.display())),
                );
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
        .filter(|(name, _)| !matches!(name.as_str(), "winit" | "acacia-winit") && is_declared_frontend_dependency(name))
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

#[path = "dependency_contract/ci_tools.rs"]
mod ci_tools;
