use super::wire_signature_contract::{wire_signature_is_acceptable, wire_signatures};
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

#[test]
fn editor_application_is_the_only_lifecycle_root() {
    let app_root = include_str!("../../app.rs");
    let application = include_str!("../../app/application.rs");
    let app_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app");

    assert!(app_root.contains("mod application;"));
    assert!(app_root.contains("use self::application::EditorApplication;"));
    assert!(app_root.contains("match EditorApplication::new() {"));
    assert!(app_root.contains("application.run()"));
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
fn one_action_context_is_the_explicit_shell_action_aggregate() {
    let app_root = include_str!("../../app.rs");
    let context = include_str!("../../app/action_context.rs");
    let registry = include_str!("../../app/action_registry.rs");
    let application = include_str!("../../app/application.rs");
    let live = include_str!("../../app/live_control.rs");

    assert!(app_root.contains("mod action_context;"));
    assert!(app_root.contains("use self::action_context::ActionContext;"));
    assert!(context.contains("#[derive(Clone)]\npub(super) struct ActionContext(Rc<ActionState>);"));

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
fn asset_actions_are_split_by_domain() {
    let coordinator_src = include_str!("../../app/asset_actions.rs");
    let browser_src = include_str!("../../app/asset_actions/browser.rs");
    let edit_src = include_str!("../../app/asset_actions/edit.rs");
    let world_src = include_str!("../../app/asset_actions/world.rs");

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
            && !coordinator_src.contains("Rc<RefCell<PlayChild>>"),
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
    write_package_test_project(temp.path(), &["acacia-rendering3d"]);
    let core = acacia_engine_packages::resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
    let manifest = acacia_engine_packages::EditorPackageBuildManifest::new("core", &core);

    let missing = missing_editor_packages_for_project(&manifest, temp.path()).unwrap();

    assert_eq!(
        missing,
        vec![
            "acacia-post".to_string(),
            "acacia-rendering".to_string(),
            "acacia-rendering3d".to_string()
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
        "the 2D/3D viewport view switch must be owned by shared acacia-rendering"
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
