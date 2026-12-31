//! Package catalog ownership, host linkage, and provider registration checks.

use acacia_editor::host::package_routes::PackageRouteHandler;
use acacia_editor::package::{NewAssetProvider, NewAssetTemplateProvider};
use acacia_editor::session::{EditorCommandStatus, EditorSession};
use acacia_editor_protocol::EditorRegistry;
use acacia_editor_protocol::routes::PackageRouteGroup;
use acacia_editor_protocol::routes::undoable::UndoableRoutes;
use acacia_engine_packages::editor_crate_links::editor_crate_links_source;
use acacia_engine_packages::{CargoFeatureContext, package_spec};
use acacia_terrain3d_editor::create::create_terrain3d_asset;
use acacia_terrain3d_editor::{PACKAGE, PLUGIN_NAME, register};

#[test]
fn acacia_terrain3d_owns_editor_crate_and_links_into_editor_hosts() {
    let spec = package_spec(PACKAGE).expect("acacia-terrain3d package spec");
    assert!(spec.crates.contains(&"acacia-terrain3d-editor"));
    assert_eq!(spec.editor_crates, ["acacia-terrain3d-editor"]);
    assert!(
        spec.editor_cli_feature_entries
            .contains(&"acacia-terrain3d-editor/host")
    );
    assert!(
        spec.editor_app_feature_entries
            .contains(&"acacia-terrain3d-editor/host")
    );
    assert!(
        spec.editor_app_feature_entries
            .contains(&"acacia-terrain3d-editor/shell")
    );

    let app_links = editor_crate_links_source(CargoFeatureContext::EditorApp);
    assert!(app_links.contains("acacia_terrain3d_editor::register(_registry);"));
    assert!(app_links.contains(PLUGIN_NAME));

    let cli_links = editor_crate_links_source(CargoFeatureContext::EditorCli);
    assert!(cli_links.contains("acacia_terrain3d_editor::register(_registry);"));
}

#[test]
fn register_adds_terrain3d_new_asset_and_template_providers() {
    let mut registry = EditorRegistry::default();
    register(&mut registry);

    let new_assets = registry.entries::<NewAssetProvider>();
    assert!(
        new_assets
            .iter()
            .any(|provider| provider.package == PACKAGE && provider.kind == "terrain3d")
    );

    let templates = registry.entries::<NewAssetTemplateProvider>();
    assert!(
        templates.iter().any(|provider| provider.package == PACKAGE
            && provider.kind == "terrain3d"
            && provider.folder == "terrains")
    );

    let route_groups = registry.entries::<PackageRouteGroup>();
    assert!(route_groups.iter().any(|group| {
        group
            .routes
            .iter()
            .any(|spec| spec.api == acacia_terrain3d_editor::routes::api::EDITOR_SESSION_TERRAIN3D_APPLY_BRUSH)
    }));

    let undoable = registry.entries::<UndoableRoutes>();
    assert!(undoable.iter().any(|group| {
        group
            .0
            .contains(&acacia_terrain3d_editor::routes::api::EDITOR_SESSION_TERRAIN3D_APPLY_BRUSH)
    }));

    let handlers = registry.entries::<PackageRouteHandler>();
    assert!(handlers.iter().any(|handler| handler.package == PACKAGE));
}

#[test]
fn create_terrain3d_refuses_project_without_terrain3d_package() {
    crate::init_registry();
    let dir = tempfile::tempdir().expect("tempdir");
    let project_dir = dir.path().join("core-only");
    std::fs::create_dir_all(project_dir.join("assets")).expect("create assets dir");
    std::fs::write(
        project_dir.join("core-only.acaprj"),
        "[project]\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n",
    )
    .expect("write core-only manifest");
    let worker = acacia_editor::project::fixture_worker_executable();
    let (mut session, _) = EditorSession::open_project(&project_dir, Some(&worker)).expect("open core-only project");

    let (result, created_path) = create_terrain3d_asset(&mut session, "Terrain3D");
    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert!(created_path.is_none());
    assert!(
        result.message.contains("acacia-terrain3d"),
        "error should name required package: {}",
        result.message
    );
}
