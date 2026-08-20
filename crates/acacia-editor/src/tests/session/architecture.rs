#[test]
fn animation_and_timeline_session_modules_are_package_split() {
    let session_src = include_str!("../../session.rs");
    let animation_src = include_str!("../../session/animation.rs");
    let timeline_src = include_str!("../../session/timeline.rs");

    assert!(
        session_src.contains(
            "#[cfg(feature = \"editor-package-acacia-animation3d\")]\n#[path = \"session/animation.rs\"]\nmod animation;"
        ) && session_src.contains(
            "#[cfg(feature = \"editor-package-acacia-timeline\")]\n#[path = \"session/timeline.rs\"]\nmod timeline;"
        ),
        "EditorSession Animation and Timeline modules must compile behind separate package features"
    );
    for token in [
        "create_animation_clip",
        "animation_clip2d_set_sample_rate",
        "animation_clip3d_set_sample_rate",
        "animation_clip2d_set_key_duration",
    ] {
        assert!(
            animation_src.contains(token),
            "Animation session module must own `{token}`"
        );
        assert!(
            !timeline_src.contains(token),
            "Timeline session module must not own Animation method `{token}`"
        );
    }
    assert!(
        timeline_src.contains("create_timeline")
            && timeline_src.contains("timeline_add_track")
            && timeline_src.contains("timeline_remove_marker"),
        "Timeline session module must own Timeline asset and structure methods"
    );
}

fn rust_sources(root: &std::path::Path) -> Vec<(std::path::PathBuf, String)> {
    fn visit(root: &std::path::Path, sources: &mut Vec<(std::path::PathBuf, String)>) {
        for entry in std::fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(&path, sources);
            } else if path.extension().and_then(std::ffi::OsStr::to_str) == Some("rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                sources.push((path, source));
            }
        }
    }

    let mut sources = Vec::new();
    visit(root, &mut sources);
    sources
}

#[test]
fn editor_session_cutover_has_no_service_paths_or_compatibility_api() {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let source_root = manifest_dir.join("src");
    assert!(!source_root.join("service.rs").exists());
    assert!(!source_root.join("service").exists());

    for (path, source) in rust_sources(&source_root) {
        if path.starts_with(source_root.join("session/tests")) {
            continue;
        }
        for forbidden in [
            "EditorService",
            "with_service(",
            ".service()",
            ".service_mut()",
            "fn service(",
            "fn service_mut(",
        ] {
            assert!(
                !source.contains(forbidden),
                "{} retained forbidden compatibility token `{forbidden}`",
                path.display()
            );
        }
    }
}

#[test]
fn editor_host_is_a_stateless_route_adapter() {
    let source = include_str!("../../host.rs");
    let dispatch = include_str!("../../host/dispatch.rs");
    let routes = include_str!("../../host/routes/mod.rs");
    assert!(source.contains("pub struct EditorHost;"));
    assert!(!source.contains("pub struct EditorHost {"));
    assert!(!source.contains("LauncherService"));
    assert!(!source.contains("inspector_editor_registry"));
    assert!(!dispatch.contains("&mut self"));
    assert!(dispatch.contains("pub fn dispatch(\n        &self,"));
    assert!(dispatch.contains("pub fn dispatch_spec(\n        &self,"));
    assert!(dispatch.contains("pub(crate) fn dispatch_json_response(\n        &self,"));
    assert!(dispatch.contains("pub fn dispatch_json(&self,"));
    assert!(routes.contains("pub(super) fn dispatch(\n    session: &mut EditorSession,"));
    assert!(!routes.contains("host: &"));
}

#[test]
fn session_tree_is_wire_free_and_uniquely_owns_play_state() {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut sources = vec![(
        manifest_dir.join("src/session.rs"),
        include_str!("../../session.rs").to_string(),
    )];
    sources.extend(
        rust_sources(&manifest_dir.join("src/session"))
            .into_iter()
            .filter(|(path, _)| !path.starts_with(manifest_dir.join("src/session/tests"))),
    );

    for (path, source) in &sources {
        for forbidden in [
            "crate::host",
            "crate::protocol",
            "acacia_editor_protocol",
            "EditorHostValue",
            "Rc<",
            "RefCell<",
        ] {
            assert!(
                !source.contains(forbidden),
                "{} couples the session aggregate through `{forbidden}`",
                path.display()
            );
        }
    }

    let aggregate = include_str!("../../session.rs");
    let body = aggregate
        .split_once("pub struct EditorSession {")
        .unwrap()
        .1
        .split_once("}\n\nimpl Default for EditorSession")
        .unwrap()
        .0;
    let fields: Vec<_> = body
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    assert_eq!(
        fields,
        [
            "workspace: WorkspaceDomain,",
            "launcher: LauncherService,",
            "extensions: ExtensionDomain,",
            "#[cfg(feature = \"editor-package-acacia-graph\")]",
            "graph: GraphDomain,",
            "jobs: JobDomain,",
            "scripts: ScriptDomain,",
            "play: PlayDomain,",
            "pending_package_refresh_recovery: Option<project::PendingPackageRefreshRecovery>,",
            "package_refresh_recovery_error: Option<String>,",
            "#[cfg(test)]",
            "package_refresh_commit_marker_fault: bool,",
            "#[cfg(test)]",
            "package_refresh_commit_marker_sync_fault: bool,",
            "#[cfg(test)]",
            "package_refresh_retirement_fault: bool,",
        ]
    );
    assert!(aggregate.contains("pub struct InspectorEditorDescriptor"));

    let workspace = include_str!("../../session/workspace.rs");
    let extensions = include_str!("../../session/extensions.rs");
    let jobs = include_str!("../../session/jobs.rs");
    let scripts = include_str!("../../session/scripts.rs");
    let play = include_str!("../../session/play.rs");
    assert_eq!(workspace.matches("struct OperationHistory").count(), 1);
    assert!(workspace.contains("pub(super) struct WorkspaceDomain"));
    assert!(workspace.contains("self.history = OperationHistory::default();"));
    assert!(!manifest_dir.join("src/session/journals.rs").exists());
    assert!(extensions.contains("pub(super) struct ExtensionDomain"));
    assert!(extensions.contains("component_manifest_fallback: Option<DescriptorManifest>"));
    assert!(jobs.contains("pub(super) struct JobDomain"));
    assert!(jobs.contains("next_id: 1,"));
    assert!(scripts.contains("pub(super) struct ScriptDomain"));
    assert!(scripts.contains("self.reload_lock_count = 0;"));
    assert!(play.contains("pub(super) struct PlayDomain"));
    assert!(play.contains("backend: Option<Box<dyn PlayModeBackend>>"));

    for (path, source) in &sources {
        for forbidden in [
            "pub use extensions",
            "pub use workspace",
            "pub use jobs::JobDomain",
            "pub use scripts::ScriptDomain",
            "pub use play::PlayDomain",
            "pub fn workspace(",
            "pub fn extensions(",
            "pub fn job_domain(",
            "pub fn script_domain(",
            "pub fn play_domain(",
            "impl Deref",
            "impl std::ops::Deref",
            "-> &WorkspaceDomain",
            "-> &mut WorkspaceDomain",
            "-> &ExtensionDomain",
            "-> &mut ExtensionDomain",
            "-> &JobDomain",
            "-> &mut JobDomain",
            "-> &ScriptDomain",
            "-> &mut ScriptDomain",
            "-> &PlayDomain",
            "-> &mut PlayDomain",
        ] {
            assert!(
                !source.contains(forbidden),
                "{} retained forbidden domain exposure `{forbidden}`",
                path.display()
            );
        }
        for line in source.lines().map(str::trim) {
            if line.starts_with("pub type ") || line.starts_with("pub use ") {
                for domain in [
                    "WorkspaceDomain",
                    "ExtensionDomain",
                    "JobDomain",
                    "ScriptDomain",
                    "PlayDomain",
                ] {
                    assert!(
                        !line.contains(domain),
                        "{} retained public domain alias or re-export `{line}`",
                        path.display()
                    );
                }
            }
        }
    }

    for (path, source) in &sources {
        let compact: String = source
            .chars()
            .filter(|character| !character.is_whitespace())
            .collect();
        for private_member in [
            ".jobs.snapshots",
            ".jobs.operations",
            ".jobs.next_id",
            ".scripts.reload_state",
            ".scripts.change_policy",
            ".scripts.reload_lock_count",
            ".play.session_state",
            ".play.backend",
            ".play.console_error_pause_enabled",
            ".play.console_collapse_enabled",
            ".play.console_clear_on_play",
        ] {
            for (offset, _) in compact.match_indices(private_member) {
                let suffix = &compact[offset + private_member.len()..];
                assert!(
                    suffix.starts_with('('),
                    "{} bypasses a session domain invariant through `{private_member}`",
                    path.display()
                );
            }
        }
    }

    for (path, source) in rust_sources(&manifest_dir.join("src/session/tests")) {
        if path.ends_with("architecture.rs") {
            continue;
        }
        for private_domain in [
            "session.workspace.",
            "session.extensions.",
            "session.jobs.",
            "session.scripts.",
            "session.play.",
        ] {
            assert!(
                !source.contains(private_domain),
                "{} bypasses the aggregate through `{private_domain}`",
                path.display()
            );
        }
    }
}

#[test]
fn ffi_handle_owns_the_explicit_host_session_pair() {
    let source = include_str!("../../host/ffi.rs");
    let body = source
        .split_once("pub struct AcaciaEditorHostHandle {")
        .unwrap()
        .1
        .split_once("}\n\n#[repr(C)]")
        .unwrap()
        .0;
    let fields: Vec<_> = body
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    assert_eq!(fields, ["host: EditorHost,", "session: EditorSession,"]);
    assert!(source.contains("handle.host.dispatch_json(&mut handle.session, request_json)"));
}

#[test]
fn jobs_wire_namespace_is_session_owned_without_an_alias() {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let protocol_root = manifest_dir.join("../acacia-editor-protocol/src");
    let sources = rust_sources(&protocol_root);
    assert!(sources
        .iter()
        .any(|(_, source)| { source.contains("Acacia.Editor.Session.Jobs.EnqueueImportAsset") }));
    for (path, source) in sources {
        assert!(
            !source.contains("Acacia.Editor.Service.Jobs")
                && !source.contains("ServiceJobs")
                && !source.contains("SERVICE_JOBS"),
            "{} retained the pre-cutover jobs namespace",
            path.display()
        );
    }
}
