use super::*;
use acacia_asset::RuntimeRole;

#[cfg(unix)]
mod cancellation;
mod paths;

fn build_context(project: &Path) -> BuildContext {
    std::fs::write(
        project.join("graph-control.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    BuildContext::new(
        project,
        crate::platform::BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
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

fn graph_from_metadata(packages: &[(&str, &str)], nodes: &[NodeSpec<'_>]) -> HostGraph {
    let packages = resolved_packages(&metadata(packages, nodes)).unwrap();
    HostGraph {
        packages: packages.clone(),
        resolved_packages: packages,
    }
}

fn graph_with_packages(packages: &[&str]) -> HostGraph {
    HostGraph {
        packages: packages
            .iter()
            .copied()
            .chain(["acacia-runtime-host"])
            .map(|name| (name.to_string(), BTreeSet::new()))
            .collect(),
        ..HostGraph::default()
    }
}

fn policy(
    profile: BuildProfile,
    target: TargetPlatform,
    host_kind: BuildHostKind,
    project_kind: ProjectKind,
    plugins: DylibPluginMode,
) -> GeneratedHostPolicy {
    GeneratedHostPolicy {
        profile,
        target,
        host_kind,
        project_kind,
        plugins,
        frame_timing: false,
    }
}

/// Holds `graph` to the dev and the release policy of a build that ships no
/// plugin library, with default reload, asserts both reach the same
/// verdict, and returns the release one.
fn validate_in_both_profiles(
    graph: &HostGraph,
    target: TargetPlatform,
    host_kind: BuildHostKind,
    project_kind: ProjectKind,
) -> Result<(), BuildError> {
    let [dev, release] = [BuildProfile::Dev, BuildProfile::Release].map(|profile| {
        let plugins = DylibPluginMode::new(false, profile, true);
        validate_host_graph(graph, &policy(profile, target, host_kind, project_kind, plugins))
    });
    assert_eq!(
        dev.is_ok(),
        release.is_ok(),
        "dev {dev:?} and release {release:?} disagree"
    );
    release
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
    validate_in_both_profiles(&graph, TargetPlatform::Linux, BuildHostKind::Std, ProjectKind::Tool).unwrap();
    assert!(
        validate_in_both_profiles(&graph, TargetPlatform::Linux, BuildHostKind::Std, ProjectKind::Runtime).is_err()
    );
    assert!(validate_in_both_profiles(&graph, TargetPlatform::MacOS, BuildHostKind::Std, ProjectKind::Tool).is_err());
    assert!(validate_in_both_profiles(&graph, TargetPlatform::Linux, BuildHostKind::NoStd, ProjectKind::Tool).is_err());
}

#[test]
fn project_kind_is_explicit_and_defaults_to_runtime() {
    let manifest: acacia_project::manifest::ProjectManifest = toml::from_str("[project]\n").unwrap();
    assert_eq!(manifest.project.kind, ProjectKind::Runtime);
    let manifest: acacia_project::manifest::ProjectManifest = toml::from_str("[project]\nkind = 'tool'\n").unwrap();
    assert_eq!(manifest.project.kind, ProjectKind::Tool);
    assert!(toml::from_str::<acacia_project::manifest::ProjectManifest>("[project]\nkind = 'unchecked'\n").is_err());
}

#[test]
fn tool_offscreen_backends_do_not_change_the_application_backend() {
    let mut graph = graph_with_packages(&["acacia-gpu", "acacia-rhi-ash", "acacia-rhi-wgpu"]);
    validate_in_both_profiles(&graph, TargetPlatform::Linux, BuildHostKind::Std, ProjectKind::Tool).unwrap();
    assert!(
        validate_in_both_profiles(&graph, TargetPlatform::Linux, BuildHostKind::Std, ProjectKind::Runtime).is_err()
    );
    graph.packages.get_mut("acacia-gpu").unwrap().insert("wgpu".into());
    assert!(validate_in_both_profiles(&graph, TargetPlatform::Linux, BuildHostKind::Std, ProjectKind::Tool).is_err());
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
        validate_in_both_profiles(&graph, target, BuildHostKind::Std, ProjectKind::Tool).unwrap();
        assert!(validate_in_both_profiles(&graph, target, BuildHostKind::Std, ProjectKind::Runtime).is_err());
    }
}

fn assert_no_std_error(graph: &HostGraph, target: TargetPlatform, finding: &str) {
    let error = validate_in_both_profiles(graph, target, BuildHostKind::NoStd, ProjectKind::Runtime).unwrap_err();
    assert!(matches!(
        &error,
        BuildError::GeneratedNoStdHostGraphStdWidening {
            finding: actual_finding
        } if actual_finding == finding
    ));
    assert_eq!(
        error.to_string(),
        format!("generated no_std host graph contains forbidden std widening: {finding}")
    );
}

#[test]
fn parse_host_graph_handles_cargo_tree_output_and_merges_features() {
    let graph = parse_host_graph(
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
fn host_graph_rejects_normal_widening_but_ignores_build_tools() {
    // Build dependencies are absent by construction because cargo tree uses --edges normal.
    let valid = HostGraph {
        packages: BTreeMap::from([
            ("acacia-gpu".to_string(), BTreeSet::new()),
            ("acacia-rhi-metal".to_string(), BTreeSet::new()),
            ("acacia-runtime-host".to_string(), BTreeSet::new()),
        ]),
        ..HostGraph::default()
    };
    validate_in_both_profiles(&valid, TargetPlatform::MacOS, BuildHostKind::Std, ProjectKind::Runtime).unwrap();

    let widened = HostGraph {
        packages: BTreeMap::from([
            (
                "acacia-app".to_string(),
                BTreeSet::from(["native-plugin-dylib".to_string()]),
            ),
            ("acacia-runtime-host".to_string(), BTreeSet::new()),
            ("libloading".to_string(), BTreeSet::new()),
        ]),
        ..HostGraph::default()
    };
    assert!(
        validate_in_both_profiles(
            &widened,
            TargetPlatform::MacOS,
            BuildHostKind::Std,
            ProjectKind::Runtime
        )
        .is_err()
    );
}

#[test]
fn host_graph_allows_the_managed_loader_without_native_plugin_loading() {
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
    validate_in_both_profiles(&graph, TargetPlatform::Linux, BuildHostKind::Std, ProjectKind::Runtime).unwrap();

    graph
        .packages
        .get_mut("acacia-runtime")
        .unwrap()
        .insert("native-plugin-dylib".into());
    assert!(
        validate_in_both_profiles(&graph, TargetPlatform::Linux, BuildHostKind::Std, ProjectKind::Runtime).is_err()
    );
    graph
        .packages
        .get_mut("acacia-runtime")
        .unwrap()
        .remove("native-plugin-dylib");
    graph.packages.get_mut("acacia-script-cs").unwrap().remove("dotnet");
    assert!(
        validate_in_both_profiles(&graph, TargetPlatform::Linux, BuildHostKind::Std, ProjectKind::Runtime).is_err()
    );
}

/// Holds `graph` to a macOS runtime project's std policy.
fn validate_plugins(graph: &HostGraph, profile: BuildProfile, plugins: DylibPluginMode) -> Result<(), BuildError> {
    validate_host_graph(
        graph,
        &policy(
            profile,
            TargetPlatform::MacOS,
            BuildHostKind::Std,
            ProjectKind::Runtime,
            plugins,
        ),
    )
}

#[test]
fn host_graph_loads_plugins_in_both_profiles_only_when_built_libraries_ship() {
    let mut graph = graph_with_packages(&["acacia-app", "acacia-runtime", "acacia-dylib"]);
    for (package, feature) in [
        ("acacia-app", "native-plugin-dylib"),
        ("acacia-runtime", "native-plugin-dylib"),
        ("acacia-dylib", "loader"),
    ] {
        graph.packages.get_mut(package).unwrap().insert(feature.into());
    }

    for (profile, hot_reload) in [(BuildProfile::Dev, false), (BuildProfile::Release, true)] {
        validate_plugins(&graph, profile, DylibPluginMode::new(true, profile, hot_reload)).unwrap();
        assert!(validate_plugins(&graph, profile, DylibPluginMode::new(false, profile, hot_reload)).is_err());
    }
    graph
        .packages
        .get_mut("acacia-runtime")
        .unwrap()
        .insert("hot-reload".into());
    for (profile, hot_reload) in [(BuildProfile::Dev, false), (BuildProfile::Release, true)] {
        assert!(validate_plugins(&graph, profile, DylibPluginMode::new(true, profile, hot_reload)).is_err());
    }
}

/// The reload chain `acacia-runtime/hot-reload` turns on, with the watcher
/// closure `acacia-fs/watch` links on every desktop target.
fn reload_graph() -> HostGraph {
    let mut graph = graph_with_packages(&[
        "acacia-fs",
        "file-id",
        "notify",
        "notify-debouncer-full",
        "notify-types",
        "walkdir",
    ]);
    for (package, features) in [
        ("acacia-runtime", &["hot-reload", "native-plugin-dylib"][..]),
        ("acacia-app", &["hot-reload", "native-plugin-dylib", "std"][..]),
        ("acacia-dylib", &["host", "hot-reload", "library", "loader", "std"][..]),
        ("acacia-fs", &["watch"][..]),
    ] {
        graph
            .packages
            .entry(package.to_string())
            .or_default()
            .extend(features.iter().map(ToString::to_string));
    }
    graph
}

#[test]
fn dev_host_graph_reloads_staged_plugin_libraries_with_the_watcher() {
    let graph = reload_graph();
    let reload = DylibPluginMode::new(true, BuildProfile::Dev, true);
    validate_plugins(&graph, BuildProfile::Dev, reload).unwrap();

    let expected_forbidden = "feature 'acacia-app::hot-reload'";
    for (profile, plugins, expected_profile) in [
        (
            BuildProfile::Release,
            DylibPluginMode::new(true, BuildProfile::Release, true),
            "release",
        ),
        (
            BuildProfile::Dev,
            DylibPluginMode::new(true, BuildProfile::Dev, false),
            "dev",
        ),
        (
            BuildProfile::Dev,
            DylibPluginMode::new(false, BuildProfile::Dev, true),
            "dev",
        ),
    ] {
        let error = validate_plugins(&graph, profile, plugins).unwrap_err();
        assert!(
            matches!(
                error,
                BuildError::Host(ref inner)
                    if matches!(
                        inner.as_ref(),
                        crate::error::HostBuildError::ForbiddenRuntimeWidening {
                            profile: err_profile,
                            forbidden,
                        } if *err_profile == expected_profile && forbidden == expected_forbidden
                    )
            ),
            "{plugins:?}: {error:?}"
        );
    }
}

#[test]
fn dev_reload_admits_only_the_reload_chain_and_the_watcher_it_needs() {
    let reload = DylibPluginMode::new(true, BuildProfile::Dev, true);
    let mut outside_chain = reload_graph();
    outside_chain
        .packages
        .insert("acacia-asset".to_string(), BTreeSet::from(["hot-reload".to_string()]));
    let error = validate_plugins(&outside_chain, BuildProfile::Dev, reload).unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::ForbiddenRuntimeWidening {
                        profile: "dev",
                        forbidden,
                    } if forbidden == "feature 'acacia-asset::hot-reload'"
                )
        ),
        "unexpected error: {error:?}"
    );

    let mut watcher_only = reload_graph();
    for features in watcher_only.packages.values_mut() {
        features.remove("hot-reload");
    }
    validate_plugins(&watcher_only, BuildProfile::Dev, reload).unwrap();
    let load = DylibPluginMode::new(true, BuildProfile::Dev, false);
    let error = validate_plugins(&watcher_only, BuildProfile::Dev, load).unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::ForbiddenRuntimeWidening {
                        profile: "dev",
                        forbidden,
                    } if forbidden == "hot-reload package 'notify'"
                )
        ),
        "unexpected error: {error:?}"
    );
    watcher_only.packages.remove("notify");
    let error = validate_plugins(&watcher_only, BuildProfile::Dev, load).unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::ForbiddenRuntimeWidening {
                        profile: "dev",
                        forbidden,
                    } if forbidden == "hot-reload package 'notify-debouncer-full'"
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn dev_reload_keeps_the_authoring_editor_and_backend_guards() {
    let reload = DylibPluginMode::new(true, BuildProfile::Dev, true);
    for (package, feature, finding) in [
        ("acacia-asset", "authoring", "feature 'acacia-asset::authoring'"),
        (
            "acacia-runtime",
            "editor-bridge",
            "feature 'acacia-runtime::editor-bridge'",
        ),
        ("acacia-project", "", "authoring package 'acacia-project'"),
        ("acacia-editor-host", "", "editor package 'acacia-editor-host'"),
        (
            "acacia-rhi-ash",
            "",
            "GPU backend 'acacia-rhi-ash' on a target that links 'acacia-rhi-metal'",
        ),
    ] {
        let mut graph = reload_graph();
        let features = graph.packages.entry(package.to_string()).or_default();
        if !feature.is_empty() {
            features.insert(feature.to_string());
        }
        let error = validate_plugins(&graph, BuildProfile::Dev, reload).unwrap_err();
        assert!(
            matches!(
                error,
                BuildError::Host(ref inner)
                    if matches!(
                        inner.as_ref(),
                        crate::error::HostBuildError::ForbiddenRuntimeWidening {
                            profile: "dev",
                            forbidden,
                        } if forbidden == finding
                    )
            ),
            "unexpected error: {error:?}"
        );
    }
}

#[test]
fn host_graph_requires_the_platform_backend_for_gpu() {
    // One target per backend, so a backend that stops being linked anywhere
    // still has to keep its guard.
    const TARGET_BACKENDS: [(TargetPlatform, &str); 3] = [
        (TargetPlatform::MacOS, "acacia-rhi-metal"),
        (TargetPlatform::Linux, "acacia-rhi-ash"),
        (TargetPlatform::Ios, "acacia-rhi-wgpu"),
    ];
    let validate = |packages: &[&str], target| {
        validate_in_both_profiles(
            &graph_with_packages(packages),
            target,
            BuildHostKind::Std,
            ProjectKind::Runtime,
        )
    };

    for (target, expected) in TARGET_BACKENDS {
        validate(&["acacia-gpu", expected], target).unwrap();

        for (_, other) in TARGET_BACKENDS.iter().filter(|(_, name)| *name != expected) {
            assert!(
                validate(&["acacia-gpu", other], target).is_err(),
                "{target:?} must reject the '{other}' backend"
            );
            assert!(
                validate(&["acacia-gpu", expected, other], target).is_err(),
                "{target:?} must reject '{other}' alongside '{expected}'"
            );
        }

        assert!(
            validate(&["acacia-gpu"], target).is_err(),
            "{target:?} must reject a GPU graph missing '{expected}'"
        );
    }
}

#[test]
fn host_graph_allows_a_headless_graph_without_any_backend() {
    validate_in_both_profiles(
        &graph_with_packages(&[]),
        TargetPlatform::Linux,
        BuildHostKind::Std,
        ProjectKind::Runtime,
    )
    .unwrap();

    // A stray backend is rejected even with no `acacia-gpu` to justify it.
    assert!(
        validate_in_both_profiles(
            &graph_with_packages(&["acacia-rhi-metal"]),
            TargetPlatform::Linux,
            BuildHostKind::Std,
            ProjectKind::Runtime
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

    validate_in_both_profiles(
        &graph,
        TargetPlatform::Linux,
        BuildHostKind::NoStd,
        ProjectKind::Runtime,
    )
    .unwrap();
}

#[test]
fn the_graph_listing_leaves_out_proc_macros_that_run_on_the_build_host() {
    let command = tree_command(
        &acacia_paths::engine_source_root(),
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

    validate_in_both_profiles(
        &graph,
        TargetPlatform::Linux,
        BuildHostKind::NoStd,
        ProjectKind::Runtime,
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
    validate_in_both_profiles(
        &no_std_only_findings,
        TargetPlatform::Linux,
        BuildHostKind::Std,
        ProjectKind::Runtime,
    )
    .unwrap();

    let existing_widening = graph_from_metadata(
        &[("host", "acacia-runtime-host"), ("dylib", "acacia-dylib")],
        &[("host", &[], &[]), ("dylib", &[], &["loader"])],
    );
    for (profile, name) in [(BuildProfile::Dev, "dev"), (BuildProfile::Release, "release")] {
        let plugins = DylibPluginMode::new(false, profile, true);
        let error = validate_host_graph(
            &existing_widening,
            &policy(
                profile,
                TargetPlatform::Linux,
                BuildHostKind::Std,
                ProjectKind::Runtime,
                plugins,
            ),
        )
        .unwrap_err();
        assert!(
            matches!(
                error,
                BuildError::Host(ref inner)
                    if matches!(
                        inner.as_ref(),
                        crate::error::HostBuildError::ForbiddenRuntimeWidening {
                            profile: err_profile,
                            forbidden,
                        } if *err_profile == name && forbidden == "feature 'acacia-dylib::loader'"
                    )
            ),
            "unexpected error: {error:?}"
        );
    }
}

#[test]
fn frame_timing_feature_is_forbidden_unless_opted_in() {
    for crate_name in ["acacia-runtime", "acacia-winit"] {
        let graph = graph_from_metadata(
            &[("host", "acacia-runtime-host"), ("target", crate_name)],
            &[("host", &[], &[]), ("target", &[], &["frame-timing"])],
        );
        let plugins = DylibPluginMode::new(false, BuildProfile::Release, false);
        let denied = policy(
            BuildProfile::Release,
            TargetPlatform::Android,
            BuildHostKind::Std,
            ProjectKind::Runtime,
            plugins,
        );
        assert!(validate_host_graph(&graph, &denied).is_err());

        let allowed = GeneratedHostPolicy {
            frame_timing: true,
            ..denied
        };
        validate_host_graph(&graph, &allowed).unwrap();
    }
}
