use super::*;

mod artifacts;
#[cfg(unix)]
mod cancellation;
mod paths;

fn build_context(project: &Path) -> BuildContext {
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"graph-control\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    BuildContext::new(
        project,
        crate::platform::BuildProfile::Dev,
        TargetPlatform::detect_host(),
    )
    .unwrap()
}

type NodeSpec<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a [&'a str]);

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

#[test]
fn tool_projects_admit_authoring_without_weakening_runtime_or_backend_guards() {
    let mut graph = graph_with_packages(&[
        "acacia-editor-host",
        "acacia-project",
        "notify",
        "acacia-gpu",
        "acacia-rhi-ash",
    ]);
    graph.packages.insert(
        "acacia-runtime".into(),
        BTreeSet::from(["authoring".into(), "hot-reload".into(), "native-plugin-dylib".into()]),
    );
    validate_release_graph(
        &graph,
        TargetPlatform::Linux,
        BuildHostKind::Std,
        ProjectKind::Tool,
        false,
    )
    .unwrap();
    assert!(
        validate_release_graph(
            &graph,
            TargetPlatform::Linux,
            BuildHostKind::Std,
            ProjectKind::Runtime,
            false
        )
        .is_err()
    );
    assert!(
        validate_release_graph(
            &graph,
            TargetPlatform::MacOS,
            BuildHostKind::Std,
            ProjectKind::Tool,
            false
        )
        .is_err()
    );
    assert!(
        validate_release_graph(
            &graph,
            TargetPlatform::Linux,
            BuildHostKind::NoStd,
            ProjectKind::Tool,
            false
        )
        .is_err()
    );
}

#[test]
fn project_kind_is_explicit_and_defaults_to_runtime() {
    let manifest: acacia_project::manifest::ProjectManifest =
        toml::from_str("[project]\nname = 'application'\n").unwrap();
    assert_eq!(manifest.project.kind, ProjectKind::Runtime);
    let manifest: acacia_project::manifest::ProjectManifest =
        toml::from_str("[project]\nname = 'application'\nkind = 'tool'\n").unwrap();
    assert_eq!(manifest.project.kind, ProjectKind::Tool);
    assert!(toml::from_str::<acacia_project::manifest::ProjectManifest>("[project]\nkind = 'unchecked'\n").is_err());
}

#[test]
fn tool_offscreen_backends_do_not_change_the_application_backend() {
    let mut graph = graph_with_packages(&["acacia-gpu", "acacia-rhi-ash", "acacia-rhi-wgpu"]);
    validate_release_graph(
        &graph,
        TargetPlatform::Linux,
        BuildHostKind::Std,
        ProjectKind::Tool,
        false,
    )
    .unwrap();
    assert!(
        validate_release_graph(
            &graph,
            TargetPlatform::Linux,
            BuildHostKind::Std,
            ProjectKind::Runtime,
            false
        )
        .is_err()
    );
    graph.packages.get_mut("acacia-gpu").unwrap().insert("wgpu".into());
    assert!(
        validate_release_graph(
            &graph,
            TargetPlatform::Linux,
            BuildHostKind::Std,
            ProjectKind::Tool,
            false
        )
        .is_err()
    );
}

#[test]
fn only_tools_may_link_the_wgpu_alternative_next_to_the_native_backend() {
    for (target, native) in [
        (TargetPlatform::MacOS, "acacia-rhi-metal"),
        (TargetPlatform::Linux, "acacia-rhi-ash"),
    ] {
        let mut graph = graph_with_packages(&["acacia-gpu", native, "acacia-rhi-wgpu"]);
        graph
            .packages
            .get_mut("acacia-gpu")
            .unwrap()
            .insert("wgpu-alternative".into());
        validate_release_graph(&graph, target, BuildHostKind::Std, ProjectKind::Tool, false).unwrap();
        assert!(validate_release_graph(&graph, target, BuildHostKind::Std, ProjectKind::Runtime, false).is_err());
    }
}

fn assert_no_std_error(graph: &ReleaseGraph, target: TargetPlatform, finding: &str) {
    let error = validate_release_graph(graph, target, BuildHostKind::NoStd, ProjectKind::Runtime, false).unwrap_err();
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
    assert_eq!(graph.packages["serde_derive"], BTreeSet::from(["default".to_string()]));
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
    validate_release_graph(
        &valid,
        TargetPlatform::MacOS,
        BuildHostKind::Std,
        ProjectKind::Runtime,
        false,
    )
    .unwrap();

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
    assert!(
        validate_release_graph(
            &widened,
            TargetPlatform::MacOS,
            BuildHostKind::Std,
            ProjectKind::Runtime,
            false
        )
        .is_err()
    );
}

#[test]
fn release_graph_allows_the_managed_loader_without_native_plugin_loading() {
    let mut graph = graph_with_packages(&["acacia-runtime", "acacia-script-cs", "acacia-dylib"]);
    graph
        .packages
        .get_mut("acacia-runtime")
        .unwrap()
        .insert("scripting".into());
    graph
        .packages
        .get_mut("acacia-script-cs")
        .unwrap()
        .insert("dotnet".into());
    graph.packages.get_mut("acacia-dylib").unwrap().insert("loader".into());
    validate_release_graph(
        &graph,
        TargetPlatform::Linux,
        BuildHostKind::Std,
        ProjectKind::Runtime,
        false,
    )
    .unwrap();

    graph
        .packages
        .get_mut("acacia-runtime")
        .unwrap()
        .insert("native-plugin-dylib".into());
    assert!(
        validate_release_graph(
            &graph,
            TargetPlatform::Linux,
            BuildHostKind::Std,
            ProjectKind::Runtime,
            false
        )
        .is_err()
    );
    graph
        .packages
        .get_mut("acacia-runtime")
        .unwrap()
        .remove("native-plugin-dylib");
    graph.packages.get_mut("acacia-script-cs").unwrap().remove("dotnet");
    assert!(
        validate_release_graph(
            &graph,
            TargetPlatform::Linux,
            BuildHostKind::Std,
            ProjectKind::Runtime,
            false
        )
        .is_err()
    );
}

#[test]
fn release_graph_loads_plugins_only_when_built_libraries_ship() {
    let mut graph = graph_with_packages(&["acacia-app", "acacia-runtime", "acacia-dylib"]);
    for (package, feature) in [
        ("acacia-app", "native-plugin-dylib"),
        ("acacia-runtime", "native-plugin-dylib"),
        ("acacia-dylib", "loader"),
    ] {
        graph.packages.get_mut(package).unwrap().insert(feature.into());
    }
    let validate = |graph: &ReleaseGraph, dylib_plugins| {
        validate_release_graph(
            graph,
            TargetPlatform::MacOS,
            BuildHostKind::Std,
            ProjectKind::Runtime,
            dylib_plugins,
        )
    };

    validate(&graph, true).unwrap();
    assert!(validate(&graph, false).is_err());
    graph
        .packages
        .get_mut("acacia-runtime")
        .unwrap()
        .insert("hot-reload".into());
    assert!(validate(&graph, true).is_err());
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
            ProjectKind::Runtime,
            false,
        )
        .unwrap();

        for (_, other) in TARGET_BACKENDS.iter().filter(|(_, name)| *name != expected) {
            assert!(
                validate_release_graph(
                    &graph_with_packages(&["acacia-gpu", other]),
                    target,
                    BuildHostKind::Std,
                    ProjectKind::Runtime,
                    false
                )
                .is_err(),
                "{target:?} must reject the '{other}' backend"
            );
            assert!(
                validate_release_graph(
                    &graph_with_packages(&["acacia-gpu", expected, other]),
                    target,
                    BuildHostKind::Std,
                    ProjectKind::Runtime,
                    false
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
                ProjectKind::Runtime,
                false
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
        ProjectKind::Runtime,
        false,
    )
    .unwrap();

    // A stray backend is rejected even with no `acacia-gpu` to justify it.
    assert!(
        validate_release_graph(
            &graph_with_packages(&["acacia-rhi-metal"]),
            TargetPlatform::Linux,
            BuildHostKind::Std,
            ProjectKind::Runtime,
            false
        )
        .is_err()
    );
}

#[test]
fn no_std_graph_rejects_the_std_runtime() {
    let graph = graph_from_metadata(
        &[("host", "acacia-runtime-host"), ("runtime", "acacia-runtime")],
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

    assert_no_std_error(&graph, TargetPlatform::Linux, "feature 'acacia-engine::std'");
}

#[test]
fn no_std_graph_judges_the_features_the_linked_graph_resolves() {
    let mut graph = graph_from_metadata(
        &[("host", "acacia-runtime-host"), ("manifest", "acacia-script-manifest")],
        &[("host", &[], &[]), ("manifest", &[], &["default", "json", "std"])],
    );
    graph
        .packages
        .insert("acacia-script-manifest".to_string(), BTreeSet::new());

    validate_release_graph(
        &graph,
        TargetPlatform::Linux,
        BuildHostKind::NoStd,
        ProjectKind::Runtime,
        false,
    )
    .unwrap();
}

#[test]
fn the_graph_listing_leaves_out_proc_macros_that_run_on_the_build_host() {
    let command = tree_command(
        &super::super::workspace_root(),
        Utf8Path::new("generated/Cargo.toml"),
        "x86_64-unknown-linux-gnu",
    )
    .unwrap();
    let args = command.get_args().collect::<Vec<_>>();
    let edges = args.iter().position(|arg| *arg == "--edges").unwrap();

    assert_eq!(args[edges + 1], "normal,no-proc-macro");
}

#[test]
fn no_std_graph_allows_libc_for_desktop_shells_only() {
    let graph = graph_from_metadata(
        &[("host", "acacia-runtime-host"), ("libc", "libc")],
        &[("host", &[], &[]), ("libc", &[], &[])],
    );

    validate_release_graph(
        &graph,
        TargetPlatform::Linux,
        BuildHostKind::NoStd,
        ProjectKind::Runtime,
        false,
    )
    .unwrap();
    assert_no_std_error(&graph, TargetPlatform::Bare, "package 'libc' for bare target");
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
        ProjectKind::Runtime,
        false,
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
            ProjectKind::Runtime,
            false
        )
        .unwrap_err()
        .to_string(),
        "generated release host graph contains forbidden runtime widening: feature 'acacia-dylib::loader'"
    );
}
