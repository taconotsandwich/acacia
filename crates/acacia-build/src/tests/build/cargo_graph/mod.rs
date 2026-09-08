use super::*;

mod artifacts;

type NodeSpec<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a [&'a str]);

fn id(repr: &str) -> PackageId {
    PackageId {
        repr: repr.to_string(),
    }
}

fn metadata(packages: &[(&str, &str)], nodes: &[NodeSpec<'_>]) -> Metadata {
    let packages = packages
        .iter()
        .map(|(id, name)| {
            serde_json::json!({
                "name": name,
                "version": "0.0.0",
                "id": id,
                "dependencies": [],
                "targets": [],
                "features": {},
                "manifest_path": format!("/{name}/Cargo.toml"),
            })
        })
        .collect::<Vec<_>>();
    let nodes = nodes
        .iter()
        .map(|(id, deps, features)| {
            let deps = deps
                .iter()
                .map(|(pkg, kind)| {
                    serde_json::json!({
                        "name": pkg,
                        "pkg": pkg,
                        "dep_kinds": [{
                            "kind": (!kind.is_empty()).then_some(*kind),
                            "target": null,
                        }],
                    })
                })
                .collect::<Vec<_>>();
            serde_json::json!({
                "id": id,
                "deps": deps,
                "dependencies": [],
                "features": features,
            })
        })
        .collect::<Vec<_>>();
    serde_json::from_value(serde_json::json!({
        "packages": packages,
        "workspace_members": [],
        "resolve": { "nodes": nodes, "root": null },
        "workspace_root": "/",
        "target_directory": "/target",
        "version": 1,
    }))
    .unwrap()
}

fn graph_from_metadata(packages: &[(&str, &str)], nodes: &[NodeSpec<'_>]) -> ReleaseGraph {
    let packages = resolved_packages(&metadata(packages, nodes)).unwrap();
    ReleaseGraph {
        packages: packages.clone(),
        resolved_packages: packages,
    }
}

fn graph_with_packages(packages: &[&str]) -> ReleaseGraph {
    ReleaseGraph {
        packages: packages
            .iter()
            .copied()
            .chain(["acacia-runtime-host"])
            .map(|name| (name.to_string(), BTreeSet::new()))
            .collect(),
        ..ReleaseGraph::default()
    }
}

fn assert_no_std_error(graph: &ReleaseGraph, target: TargetPlatform, finding: &str) {
    let error = validate_release_graph(graph, target, BuildHostKind::NoStd).unwrap_err();
    assert!(matches!(
        &error,
        CliError::GeneratedNoStdHostGraphStdWidening {
            finding: actual_finding
        } if actual_finding == finding
    ));
    assert_eq!(
        error.to_string(),
        format!("generated no_std host graph contains forbidden std widening: {finding}")
    );
}

#[test]
fn direct_dependency_uses_resolved_package_identity_not_dependency_key() {
    let graph = metadata(
        &[("plugin", "gameplay"), ("scripts", "acacia-script-rs")],
        &[("plugin", &[("scripts", "")], &[]), ("scripts", &[], &[])],
    );
    assert!(has_direct_normal_dependency(&graph, &id("plugin"), "acacia-script-rs").unwrap());
}

#[test]
fn build_only_script_dependency_is_not_a_script_host() {
    let graph = metadata(
        &[("plugin", "gameplay"), ("scripts", "acacia-script-rs")],
        &[
            ("plugin", &[("scripts", "build")], &[]),
            ("scripts", &[], &[]),
        ],
    );
    assert!(!has_direct_normal_dependency(&graph, &id("plugin"), "acacia-script-rs").unwrap());
}

#[test]
fn cargo_metadata_detects_a_renamed_target_specific_script_dependency() {
    let directory = tempfile::tempdir().unwrap();
    let plugin = directory.path().join("plugin");
    let scripts = directory.path().join("scripts");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(scripts.join("src")).unwrap();
    std::fs::write(plugin.join("src/lib.rs"), "").unwrap();
    std::fs::write(scripts.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        scripts.join("Cargo.toml"),
        "[package]\nname = \"acacia-script-rs\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[workspace]\n",
    )
    .unwrap();
    let plugin_manifest = "\
[package]
name = \"gameplay\"
version = \"0.0.0\"
edition = \"2021\"
[workspace]
[target.'cfg(target_os = \"macos\")'.dependencies]
script-api = { package = \"acacia-script-rs\", path = \"../scripts\" }
";
    std::fs::write(plugin.join("Cargo.toml"), plugin_manifest).unwrap();
    let parsed = toml::from_str(plugin_manifest).unwrap();

    assert!(
        plugin_build_info(
            &plugin,
            "gameplay",
            &parsed,
            TargetPlatform::MacOS.fixed_rust_target().unwrap(),
            false,
        )
        .unwrap()
        .carries_rust_scripts
    );
    assert!(
        !plugin_build_info(
            &plugin,
            "gameplay",
            &parsed,
            TargetPlatform::Linux.fixed_rust_target().unwrap(),
            false,
        )
        .unwrap()
        .carries_rust_scripts
    );
}

#[test]
fn parse_release_graph_handles_cargo_tree_output_and_merges_features() {
    let graph = parse_release_graph(
        "\
acacia-runtime-host v0.0.0 (/tmp/runtime-host)\t
acacia-app v0.1.0 (/tmp/acacia-app)\tnative-plugin-dylib,window
serde_derive v1.0.219 (proc-macro)\tdefault (*)
libloading v0.8.8\t
acacia-app v0.1.0 (/tmp/acacia-app)\tauthoring (*)
",
    )
    .unwrap();

    assert_eq!(
        graph.packages["acacia-app"],
        BTreeSet::from([
            "authoring".to_string(),
            "native-plugin-dylib".to_string(),
            "window".to_string(),
        ])
    );
    assert!(graph.packages["acacia-runtime-host"].is_empty());
    assert_eq!(
        graph.packages["serde_derive"],
        BTreeSet::from(["default".to_string()])
    );
    assert!(graph.packages["libloading"].is_empty());
}

#[test]
fn release_graph_rejects_normal_widening_but_ignores_build_tools() {
    // Build dependencies are absent by construction because cargo tree uses --edges normal.
    let valid = ReleaseGraph {
        packages: BTreeMap::from([
            ("acacia-gpu".to_string(), BTreeSet::new()),
            ("acacia-rhi-metal".to_string(), BTreeSet::new()),
            ("acacia-runtime-host".to_string(), BTreeSet::new()),
        ]),
        ..ReleaseGraph::default()
    };
    validate_release_graph(&valid, TargetPlatform::MacOS, BuildHostKind::Std).unwrap();

    let widened = ReleaseGraph {
        packages: BTreeMap::from([
            (
                "acacia-app".to_string(),
                BTreeSet::from(["native-plugin-dylib".to_string()]),
            ),
            ("acacia-runtime-host".to_string(), BTreeSet::new()),
            ("libloading".to_string(), BTreeSet::new()),
        ]),
        ..ReleaseGraph::default()
    };
    assert!(validate_release_graph(&widened, TargetPlatform::MacOS, BuildHostKind::Std).is_err());
}

#[test]
fn release_graph_requires_the_platform_backend_for_gpu() {
    // One target per backend, so a backend that stops being linked anywhere
    // still has to keep its guard.
    const TARGET_BACKENDS: [(TargetPlatform, &str); 3] = [
        (TargetPlatform::MacOS, "acacia-rhi-metal"),
        (TargetPlatform::Linux, "acacia-rhi-ash"),
        (TargetPlatform::Ios, "acacia-rhi-wgpu"),
    ];

    for (target, expected) in TARGET_BACKENDS {
        validate_release_graph(
            &graph_with_packages(&["acacia-gpu", expected]),
            target,
            BuildHostKind::Std,
        )
        .unwrap();

        for (_, other) in TARGET_BACKENDS.iter().filter(|(_, name)| *name != expected) {
            assert!(
                validate_release_graph(
                    &graph_with_packages(&["acacia-gpu", other]),
                    target,
                    BuildHostKind::Std,
                )
                .is_err(),
                "{target:?} must reject the '{other}' backend"
            );
            assert!(
                validate_release_graph(
                    &graph_with_packages(&["acacia-gpu", expected, other]),
                    target,
                    BuildHostKind::Std,
                )
                .is_err(),
                "{target:?} must reject '{other}' alongside '{expected}'"
            );
        }

        assert!(
            validate_release_graph(
                &graph_with_packages(&["acacia-gpu"]),
                target,
                BuildHostKind::Std,
            )
            .is_err(),
            "{target:?} must reject a GPU graph missing '{expected}'"
        );
    }
}

#[test]
fn release_graph_allows_a_headless_graph_without_any_backend() {
    validate_release_graph(
        &graph_with_packages(&[]),
        TargetPlatform::Linux,
        BuildHostKind::Std,
    )
    .unwrap();

    // A stray backend is rejected even with no `acacia-gpu` to justify it.
    assert!(validate_release_graph(
        &graph_with_packages(&["acacia-rhi-metal"]),
        TargetPlatform::Linux,
        BuildHostKind::Std,
    )
    .is_err());
}

#[test]
fn no_std_graph_rejects_the_std_runtime() {
    let graph = graph_from_metadata(
        &[
            ("host", "acacia-runtime-host"),
            ("runtime", "acacia-runtime"),
        ],
        &[("host", &[], &[]), ("runtime", &[], &[])],
    );

    assert_no_std_error(&graph, TargetPlatform::Linux, "package 'acacia-runtime'");
}

#[test]
fn no_std_graph_rejects_tokio() {
    let graph = graph_from_metadata(
        &[("host", "acacia-runtime-host"), ("tokio", "tokio")],
        &[("host", &[], &[]), ("tokio", &[], &[])],
    );

    assert_no_std_error(&graph, TargetPlatform::Linux, "package 'tokio'");
}

#[test]
fn no_std_graph_rejects_std_features_on_engine_crates() {
    let graph = graph_from_metadata(
        &[("host", "acacia-runtime-host"), ("engine", "acacia-engine")],
        &[("host", &[], &[]), ("engine", &[], &["alloc", "std"])],
    );

    assert_no_std_error(
        &graph,
        TargetPlatform::Linux,
        "feature 'acacia-engine::std'",
    );
}

#[test]
fn no_std_graph_allows_libc_for_desktop_shells_only() {
    let graph = graph_from_metadata(
        &[("host", "acacia-runtime-host"), ("libc", "libc")],
        &[("host", &[], &[]), ("libc", &[], &[])],
    );

    validate_release_graph(&graph, TargetPlatform::Linux, BuildHostKind::NoStd).unwrap();
    assert_no_std_error(
        &graph,
        TargetPlatform::Bare,
        "package 'libc' for bare target",
    );
}

#[test]
fn std_graph_rules_are_unchanged() {
    let no_std_only_findings = graph_from_metadata(
        &[
            ("host", "acacia-runtime-host"),
            ("runtime", "acacia-runtime"),
            ("tokio", "tokio"),
            ("engine", "acacia-engine"),
            ("libc", "libc"),
        ],
        &[
            ("host", &[], &[]),
            ("runtime", &[], &[]),
            ("tokio", &[], &[]),
            ("engine", &[], &["std"]),
            ("libc", &[], &[]),
        ],
    );
    validate_release_graph(
        &no_std_only_findings,
        TargetPlatform::Linux,
        BuildHostKind::Std,
    )
    .unwrap();

    let existing_widening = graph_from_metadata(
        &[("host", "acacia-runtime-host"), ("dylib", "acacia-dylib")],
        &[("host", &[], &[]), ("dylib", &[], &["loader"])],
    );
    assert_eq!(
        validate_release_graph(
            &existing_widening,
            TargetPlatform::Linux,
            BuildHostKind::Std,
        )
        .unwrap_err()
        .to_string(),
        "generated release host graph contains forbidden runtime widening: feature 'acacia-dylib::loader'"
    );
}
