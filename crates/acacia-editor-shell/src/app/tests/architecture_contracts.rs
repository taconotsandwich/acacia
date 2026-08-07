use super::*;

fn retained_fields<'a>(source: &'a str, declaration: &str) -> &'a str {
    let start = source
        .find(declaration)
        .unwrap_or_else(|| panic!("missing `{declaration}`"));
    let body = &source[start + declaration.len()..];
    let end = body
        .find("\n}")
        .unwrap_or_else(|| panic!("unterminated `{declaration}`"));
    &body[..end]
}

pub(super) fn app_rust_sources(root: &std::path::Path, sources: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(root).expect("read app source directory") {
        let path = entry.expect("read app source entry").path();
        if path.is_dir() {
            if path.file_name().and_then(|name| name.to_str()) != Some("tests") {
                app_rust_sources(&path, sources);
            }
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("rs") {
            sources.push(path);
        }
    }
}

fn wire_signatures(source: &str) -> Vec<&str> {
    let mut signatures = Vec::new();
    let mut remaining = source;
    while let Some(start) = remaining.find("fn wire_") {
        let function = &remaining[start..];
        let end = function
            .find('{')
            .unwrap_or_else(|| panic!("unterminated wire function signature"));
        signatures.push(&function[..end]);
        remaining = &function[end + 1..];
    }
    signatures
}

fn wire_parameters(signature: &str) -> Vec<&str> {
    let open = signature.find('(').expect("wire signature must have `(`");
    let mut paren_depth = 0;
    let mut close = None;
    for (index, character) in signature[open + 1..].char_indices() {
        match character {
            '(' => paren_depth += 1,
            ')' if paren_depth == 0 => {
                close = Some(open + 1 + index);
                break;
            }
            ')' => paren_depth -= 1,
            _ => {}
        }
    }
    let close = close.expect("wire signature must have a matching `)`");
    let parameters = &signature[open + 1..close];
    let mut split = Vec::new();
    let mut start = 0;
    let mut paren_depth = 0;
    let mut angle_depth = 0;

    for (index, character) in parameters.char_indices() {
        match character {
            '(' => paren_depth += 1,
            ')' => paren_depth -= 1,
            '<' => angle_depth += 1,
            '>' if angle_depth > 0 => angle_depth -= 1,
            ',' if paren_depth == 0 && angle_depth == 0 => {
                split.push(parameters[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    if !parameters[start..].trim().is_empty() {
        split.push(parameters[start..].trim());
    }
    split
}

fn wire_signature_is_acceptable(signature: &str) -> bool {
    signature.contains("&ActionContext")
        || wire_parameters(signature).into_iter().all(|parameter| {
            if parameter == "&self" {
                return true;
            }
            let Some((_, parameter_type)) = parameter.split_once(':') else {
                return false;
            };
            let parameter_type = parameter_type.trim();
            parameter_type == "ActionSurface<'_>" || parameter_type.starts_with("impl Fn")
        })
}

fn assert_ordered(source: &str, steps: &[&str], contract: &str) {
    let mut cursor = 0;
    for step in steps {
        cursor = source[cursor..]
            .find(step)
            .map(|index| cursor + index)
            .unwrap_or_else(|| panic!("{contract} must contain `{step}` in order"));
    }
}

#[test]
fn editor_application_is_the_only_lifecycle_root() {
    let app_root = include_str!("../../app.rs");
    let application = include_str!("../application.rs");
    let app_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app");

    assert!(app_root.contains("mod application;"));
    assert!(app_root.contains("use self::application::EditorApplication;"));
    assert!(app_root.contains("EditorApplication::new()?.run()"));
    assert!(!app_root.contains("mod bootstrap;") && !app_root.contains("bootstrap::"));
    assert!(!app_root.contains("mod startup_context;"));
    assert!(!app_dir.join("bootstrap.rs").exists());
    assert!(!app_dir.join("startup_context.rs").exists());

    assert_eq!(
        application
            .matches("pub(super) struct EditorApplication {")
            .count(),
        1
    );
    assert_eq!(application.matches("enum ApplicationState {").count(), 1);
    assert!(!application.contains("Rc<EditorApplication>"));
    assert!(!application.contains("#[derive(Clone)]\npub(super) struct EditorApplication"));
    assert!(!application.contains("impl Clone for EditorApplication"));
    let owner = retained_fields(application, "pub(super) struct EditorApplication {");
    for field in [
        "window: Option<MainWindow>",
        "gpu_context: Option<EditorGpuContext>",
        "state: Option<ApplicationState>",
        "viewport_timer: Option<slint::Timer>",
        "live_endpoint: Option<LiveEndpoint>",
    ] {
        assert!(owner.contains(field), "lifecycle root must own `{field}`");
    }
    assert_eq!(
        owner.lines().filter(|line| !line.trim().is_empty()).count(),
        5,
        "EditorApplication must retain only top-level lifecycle resources"
    );

    for compatibility_surface in [
        "StartupContext",
        "struct Bootstrap",
        "type EditorApplication",
        "impl std::ops::Deref",
        "impl Deref",
        "impl AsRef<ActionContext>",
        "pub(super) fn run_editor",
        "pub(super) fn bootstrap",
    ] {
        assert!(
            !application.contains(compatibility_surface),
            "application retained compatibility surface `{compatibility_surface}`"
        );
    }
    assert!(!app_root.contains("pub use self::application"));
}

#[test]
fn editor_application_constructs_runs_and_shuts_down_one_owned_graph() {
    let source = include_str!("../application.rs");

    assert_ordered(
        source,
        &[
            "EditorGpuContext::initialize()?",
            "startup_project_path()",
            "build_startup_editor(&startup_project_root, smoke_mode)?",
            "MainWindow::new()?",
            "if smoke_mode {",
            "ProjectWindowCoordinator::from_current_process()?",
            "create_startup_renderers(",
            "RenderCoordinator::new(",
            ".install_play_backend(RuntimePlayBackend::new())",
            "BackgroundWorkCoordinator::new(",
            "PlayPresentation::new(&session, &render, &dock)",
            "ActionContext::compose(ActionState {",
            "wire_actions(ActionSurface::main(&window), &actions);",
            "wire_main_window_close_guard(&window, &actions);",
            "start_viewport_timer(&window, &actions, &viewport_input)",
            "LiveDispatcher::new(host, actions.clone())",
        ],
        "application composition",
    );

    let run = source
        .find("fn run_interactive(&mut self)")
        .expect("interactive run boundary");
    let shutdown = source[run..]
        .find("fn shutdown(&mut self)")
        .map(|index| run + index)
        .expect("shutdown boundary");
    assert_ordered(
        &source[run..shutdown],
        &[
            ".show()?",
            "live_dispatcher\n                .take()",
            "self.live_endpoint = Some(LiveEndpoint::start(",
            "request_startup_maximize(window)",
            ".floating_windows()\n            .restore_panels(window, actions)",
            ".run()",
        ],
        "interactive run",
    );
    assert_ordered(
        &source[shutdown..],
        &[
            "drop(self.live_endpoint.take())",
            "drop(self.viewport_timer.take())",
            "drop(live_dispatcher)",
            "actions.background().shutdown()",
            "actions.ui().floating_windows().release_all_windows()",
            "actions.render().shutdown()",
            "actions.ui().thumbnails().clear_all()",
            "actions.ui().toasts().clear()",
            "drop(viewport_input)",
            "drop(actions)",
            "drop(self.window.take())",
            "drop(self.gpu_context.take())",
        ],
        "application shutdown",
    );
    assert!(source.contains("let result = match self.state.as_ref()"));
    assert!(source.contains("self.shutdown();\n        result"));
    assert!(source.contains(
        "impl Drop for EditorApplication {\n    fn drop(&mut self) {\n        self.shutdown();\n    }\n}"
    ));

    let endpoint = include_str!("../live_endpoint.rs");
    let live = include_str!("../live_control.rs");
    assert!(!endpoint.contains("thread_local!"));
    assert!(!live.contains("thread_local!") && !live.contains("static LIVE"));
    assert!(endpoint.contains("pub(super) struct LiveEndpoint"));
    assert!(live.contains("pub(super) struct LiveDispatcher"));
    assert!(!live.contains("LiveControlState"));
}

#[test]
fn one_action_context_is_the_explicit_shell_action_aggregate() {
    let app_root = include_str!("../../app.rs");
    let context = include_str!("../action_context.rs");
    let registry = include_str!("../action_registry.rs");
    let application = include_str!("../application.rs");
    let live = include_str!("../live_control.rs");

    assert!(app_root.contains("mod action_context;"));
    assert!(app_root.contains("use self::action_context::ActionContext;"));
    assert!(context.contains("#[derive(Clone)]\npub(super) struct ActionContext(Rc<ActionState>);"));

    let state = retained_fields(context, "pub(super) struct ActionState {");
    for handle in [
        "session: Rc<RefCell<EditorSession>>",
        "project_root: Rc<PathBuf>",
        "project_windows: Rc<ProjectWindowCoordinator>",
        "play_presentation: PlayPresentation",
        "render: RenderCoordinator",
        "background: BackgroundWorkCoordinator",
        "dock: Rc<RefCell<DockState>>",
        "profiler_ui: Rc<RefCell<ProfilerUiState>>",
        "managed_editor: Rc<RefCell<ManagedEditorDeclarations>>",
        "ui: UiResources",
    ] {
        assert!(
            state.contains(handle),
            "ActionState must retain the canonical action handle `{handle}`"
        );
    }
    assert_eq!(
        state
            .lines()
            .filter(|line| line.trim_start().starts_with("pub(super) "))
            .count(),
        11,
        "ActionState must be the exact eleven-handle action aggregate"
    );

    assert!(registry.contains(
        "pub(super) fn wire_actions(surface: ActionSurface<'_>, actions: &ActionContext)"
    ));
    assert!(!registry.contains("#[allow(clippy::too_many_arguments)]"));
    for loose_handle in [
        "EditorSession",
        "ProjectWindowCoordinator",
        "PlayPresentation",
        "RenderCoordinator",
        "BackgroundWorkCoordinator",
        "DockState",
        "ProfilerUiState",
        "ManagedEditorDeclarations",
        "PathBuf",
    ] {
        assert!(
            !registry.contains(loose_handle),
            "action registry bypassed ActionContext with `{loose_handle}`"
        );
    }

    let dispatcher = retained_fields(live, "pub(super) struct LiveDispatcher {");
    assert!(dispatcher.contains("host: EditorHost,"));
    assert!(dispatcher.contains("actions: ActionContext,"));
    assert_eq!(
        dispatcher
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count(),
        2,
        "LiveDispatcher must retain only the stateless host and shared actions"
    );
    assert!(!live.contains("LiveControlState"));

    let source_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let app_dir = source_root.join("app");
    let mut sources = vec![source_root.join("app.rs")];
    app_rust_sources(&app_dir, &mut sources);
    let composition_count = sources
        .iter()
        .map(|path| std::fs::read_to_string(path).expect("read app Rust source"))
        .map(|source| source.matches("ActionContext::compose(").count())
        .sum::<usize>();
    assert_eq!(
        composition_count, 1,
        "the composition root must compose exactly one ActionContext"
    );
    assert!(application.contains("ActionContext::compose(ActionState {"));
    assert!(application.contains("wire_actions(ActionSurface::main(&window), &actions);"));
    assert!(application.contains("LiveDispatcher::new(host, actions.clone())"));
    assert_eq!(
        wire_signatures(
            "fn wire_private() {} pub(crate) async fn wire_async(context: &ActionContext) {}"
        )
        .len(),
        2,
        "wire scan must cover private and async installers"
    );
    assert!(wire_signature_is_acceptable(
        "fn wire_a(surface: ActionSurface<'_>)"
    ));
    assert!(wire_signature_is_acceptable(
        "fn wire_injected(\
            surface: ActionSurface<'_>, \
            dispatch: impl Fn(&MainWindow, String, String, DropPosition) + 'static,\
        )"
    ));
    assert!(!wire_signature_is_acceptable(
        "fn wire_b(session: &EditorSession)"
    ));

    for path in &sources {
        let source = std::fs::read_to_string(path).expect("read app Rust source");
        for signature in wire_signatures(&source) {
            assert!(
                wire_signature_is_acceptable(signature),
                "{} retained a loose-handle installer `{signature}`",
                path.display()
            );
        }
    }
}

#[test]
fn app_viewport_types_flow_through_viewport_contract() {
    let main_src = include_str!("../../main.rs");
    let contract_src = include_str!("../../viewport_contract.rs");

    assert!(
        main_src
            .contains("#[cfg(feature = \"editor-package-acacia-editor\")]\nmod viewport_contract;"),
        "editor shell must expose a single viewport contract facade to app modules"
    );
    assert!(
        contract_src.contains("pub struct TransformValues")
            && contract_src.contains("pub struct ViewportDebugStats")
            && contract_src.contains("pub enum ViewportViewMode")
            && contract_src.contains("ViewportRenderer")
            && contract_src.contains("pub use crate::viewport::ViewportRenderer;")
            && contract_src
                .contains("pub use crate::viewport_base::{GizmoTool, ViewportRenderer};")
            && contract_src.contains("pub use acacia_gizmos::GizmoTool;"),
        "viewport contract must own shared viewport types and select the renderer implementation"
    );

    for (name, src) in [
        ("action_registry.rs", include_str!("../action_registry.rs")),
        ("app_state.rs", include_str!("../app_state.rs")),
        ("asset_actions.rs", include_str!("../asset_actions.rs")),
        (
            "asset_preview_input.rs",
            include_str!("../asset_preview_input.rs"),
        ),
        (
            "background_work/builds.rs",
            include_str!("../background_work/builds.rs"),
        ),
        ("console_actions.rs", include_str!("../console_actions.rs")),
        ("live_endpoint.rs", include_str!("../live_endpoint.rs")),
        ("play_actions.rs", include_str!("../play_actions.rs")),
        ("play_runtime.rs", include_str!("../play_runtime.rs")),
        (
            "profiler_actions.rs",
            include_str!("../profiler_actions.rs"),
        ),
        ("render_timer.rs", include_str!("../render_timer.rs")),
        ("script_build.rs", include_str!("../script_build.rs")),
        ("smoke_mode.rs", include_str!("../smoke_mode.rs")),
        ("viewport_input.rs", include_str!("../viewport_input.rs")),
        (
            "viewport_context.rs",
            include_str!("../viewport_context.rs"),
        ),
        (
            "viewport_preview.rs",
            include_str!("../viewport_preview.rs"),
        ),
        (
            "viewport_startup.rs",
            include_str!("../viewport_startup.rs"),
        ),
        (
            "viewport_surfaces.rs",
            include_str!("../viewport_surfaces.rs"),
        ),
    ] {
        assert!(
            !src.contains("use crate::viewport::")
                && !src.contains("use crate::viewport_base::")
                && !src.contains("use acacia_gizmos::GizmoTool"),
            "{name} must import viewport types through viewport_contract"
        );
    }
}

#[test]
fn asset_actions_are_split_by_domain() {
    let coordinator_src = include_str!("../asset_actions.rs");
    let browser_src = include_str!("../asset_actions/browser.rs");
    let edit_src = include_str!("../asset_actions/edit.rs");
    let world_src = include_str!("../asset_actions/world.rs");

    for delegate in [
        "browser::wire_asset_browser_actions(surface, actions);",
        "edit::wire_asset_edit_actions(surface, actions);",
        "world::wire_asset_world_actions(surface, actions);",
    ] {
        assert!(
            coordinator_src.contains(delegate),
            "asset action coordinator must delegate `{delegate}`"
        );
    }
    assert!(
        !coordinator_src.contains("play_backend")
            && !coordinator_src.contains("playing: &Rc<RefCell<bool>>")
            && !coordinator_src.contains("Rc<RefCell<PlaySessionState>>")
            && !coordinator_src.contains("Rc<RefCell<RuntimePlayBackend>>"),
        "asset action wiring must receive the EditorSession, never a second play authority"
    );

    for callback in [
        "on_select_asset",
        "on_open_reference_asset",
        "on_select_project_settings",
        "on_select_folder",
        "on_import_asset",
        "on_reimport_asset",
        "on_reimport_stale_assets",
        "on_refresh_assets",
        "on_asset_filter_changed",
    ] {
        assert!(
            browser_src.contains(callback),
            "asset browser module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "asset action coordinator must not own `{callback}`"
        );
    }

    for callback in [
        "on_rename_asset",
        "on_set_asset_labels",
        "on_move_asset",
        "on_delete_asset",
        "on_open_asset",
        "on_reveal_asset",
    ] {
        assert!(
            edit_src.contains(callback),
            "asset edit module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "asset action coordinator must not own `{callback}`"
        );
    }

    for callback in [
        "on_instantiate_node_asset",
        "on_drop_asset_onto_node",
        "on_drop_asset_onto_viewport",
    ] {
        assert!(
            world_src.contains(callback),
            "asset world module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "asset action coordinator must not own `{callback}`"
        );
    }
}

#[test]
fn editor_package_manifest_reports_direct_launch_missing_packages() {
    let temp = tempfile::tempdir().unwrap();
    write_package_test_project(temp.path(), &["acacia-render3d"]);
    let core = acacia_engine_packages::resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
    let manifest = acacia_engine_packages::EditorPackageBuildManifest::new("core", &core);

    let missing = missing_editor_packages_for_project(&manifest, temp.path()).unwrap();

    assert_eq!(
        missing,
        vec![
            "acacia-post".to_string(),
            "acacia-render".to_string(),
            "acacia-render3d".to_string()
        ]
    );
}

#[test]
fn viewport_view_mode_switch_is_owned_by_shared_rendering() {
    let source = include_str!("../../../ui/panels/viewport.slint");
    let view_group = source
        .find("view-group := HorizontalLayout")
        .expect("viewport view mode group must exist");
    let group_source = &source[view_group..];

    assert!(
        source.contains("if ViewportContract.can-use-render-view-mode: Rectangle")
            && source.contains("ViewportContract.set-viewport-view-mode(0)")
            && source.contains("ViewportContract.set-viewport-view-mode(1)"),
        "the 2D/3D viewport view switch must be owned by shared acacia-render"
    );
    assert!(
        !group_source.contains("can-create-world-2d")
            && !group_source.contains("can-create-world-3d")
            && !group_source.contains("render2d")
            && !group_source.contains("render3d"),
        "viewport view-mode buttons must not be gated by render2d/render3d world creation"
    );
}

#[test]
fn unique_asset_stem_skips_taken_stems_ignoring_extension_and_case() {
    let assets = [
        asset_at("assets/materials/Material.acaciadata"),
        asset_at("assets/materials/material2.acaciadata"),
        asset_at("assets/meshes/Material.mesh"),
    ];
    // Material + Material2 are taken under materials/ (case-insensitively);
    // the meshes/ entry does not count. Mesh extension is ignored.
    assert_eq!(
        unique_asset_stem(&assets, "materials", "Material"),
        "Material3"
    );
}

#[test]
fn unique_asset_stem_ignores_assets_in_nested_subfolders() {
    let assets = [asset_at("assets/meshes/sub/Cube.mesh")];
    // The nested asset is not an immediate child of meshes/, so Cube is free.
    assert_eq!(unique_asset_stem(&assets, "meshes", "Cube"), "Cube");
}

#[test]
fn node_asset_stem_keeps_a_plain_node_name() {
    assert_eq!(node_asset_stem("Player"), "Player");
    // Inner spaces are preserved; only the surrounding whitespace is trimmed.
    assert_eq!(node_asset_stem("  Enemy Spawner  "), "Enemy Spawner");
}

#[test]
fn node_asset_stem_strips_path_and_extension_separators() {
    // The writer treats `/`, `\\`, and `.` as path/extension separators, so they
    // are dropped from the default stem.
    assert_eq!(node_asset_stem("a/b\\c.d"), "abcd");
    assert_eq!(node_asset_stem("Level.01"), "Level01");
}

#[test]
fn node_asset_stem_falls_back_when_nothing_usable_remains() {
    assert_eq!(node_asset_stem(""), "NodeAsset");
    assert_eq!(node_asset_stem("   "), "NodeAsset");
    // A name made entirely of stripped separators also falls back.
    assert_eq!(node_asset_stem("..//\\"), "NodeAsset");
}

#[test]
fn parse_labels_trims_and_drops_empties() {
    assert_eq!(
        parse_labels(" hero ,  enemy,prop "),
        vec!["hero".to_string(), "enemy".to_string(), "prop".to_string()]
    );
    // Trailing/leading commas and whitespace-only entries never yield a blank
    // label; an all-empty input collapses to no labels (clears them).
    assert_eq!(
        parse_labels("a,,b, ,"),
        vec!["a".to_string(), "b".to_string()]
    );
    assert!(parse_labels("").is_empty());
    assert!(parse_labels("   ,  , ").is_empty());
}

#[test]
fn unique_folder_name_skips_existing_sibling_folders() {
    let assets = [
        asset_at("assets/NewFolder/a.txt"),
        asset_at("assets/NewFolder2/b.txt"),
    ];
    assert_eq!(unique_folder_name(&assets, "", "NewFolder"), "NewFolder3");
}

#[test]
fn unique_folder_name_scopes_to_parent_folder() {
    let assets = [
        asset_at("assets/textures/NewFolder/a.txt"),
        asset_at("assets/other/NewFolder/b.txt"),
    ];
    // Only textures/NewFolder counts under parent "textures"; the root-level
    // sibling NewFolder is free again under a different parent.
    assert_eq!(
        unique_folder_name(&assets, "textures", "NewFolder"),
        "NewFolder2"
    );
    assert_eq!(unique_folder_name(&assets, "", "NewFolder"), "NewFolder");
}
