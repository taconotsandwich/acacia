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
    assert!(
        spec.editor_app_feature_entries
            .contains(&"acacia-terrain3d-editor/world-view")
    );

    let app_links = editor_crate_links_source(CargoFeatureContext::EditorApp);
    assert!(app_links.contains("acacia_terrain3d_editor::register(_registry);"));
    assert!(app_links.contains(PLUGIN_NAME));
    assert!(
        app_links.contains("feature = \"editor-package-acacia-terrain3d\""),
        "acacia-terrain3d-editor registration must stay gated on editor-package-acacia-terrain3d"
    );

    let editor_spec = package_spec("acacia-editor").expect("acacia-editor package spec");
    assert!(
        !editor_spec
            .editor_app_feature_entries
            .contains(&"acacia-terrain3d-editor/world-view"),
        "core editor package must not turn on acacia-terrain3d-editor/world-view"
    );
    let render3d_spec = package_spec("acacia-rendering3d").expect("acacia-rendering3d package spec");
    assert!(
        !render3d_spec
            .editor_app_feature_entries
            .contains(&"acacia-terrain3d-editor/world-view"),
        "acacia-rendering3d must not turn on acacia-terrain3d-editor/world-view"
    );

    let cli_links = editor_crate_links_source(CargoFeatureContext::EditorCli);
    assert!(cli_links.contains("acacia_terrain3d_editor::register(_registry);"));
}

#[cfg(feature = "world-view")]
#[test]
fn world_view_without_terrain3d_registration_installs_no_terrain_plugins() {
    use acacia_app::App;
    use acacia_editor_host::world_view::stages::{WorldViewAppStage, apply_world_view_stages};
    use acacia_terrain::{TerrainDebugSettings, TerrainGpuReleaseQueue, TerrainRenderSettings};

    let empty_registry = EditorRegistry::default();
    let mut app_without_terrain = App::new();
    apply_world_view_stages(
        &mut app_without_terrain,
        empty_registry
            .entries::<WorldViewAppStage>()
            .iter()
            .map(|stage| &stage.0),
    );
    assert!(
        app_without_terrain
            .world
            .get_resource::<TerrainGpuReleaseQueue>()
            .is_none()
    );
    assert!(
        app_without_terrain
            .world
            .get_resource::<TerrainDebugSettings>()
            .is_none()
    );
    assert!(
        app_without_terrain
            .world
            .get_resource::<TerrainRenderSettings>()
            .is_none()
    );

    let mut terrain_registry = EditorRegistry::default();
    register(&mut terrain_registry);
    let mut app_with_terrain = App::new();
    apply_world_view_stages(
        &mut app_with_terrain,
        terrain_registry
            .entries::<WorldViewAppStage>()
            .iter()
            .map(|stage| &stage.0),
    );
    assert!(
        app_with_terrain
            .world
            .get_resource::<TerrainGpuReleaseQueue>()
            .is_some()
    );
    assert!(app_with_terrain.world.get_resource::<TerrainDebugSettings>().is_some());
    assert!(app_with_terrain.world.get_resource::<TerrainRenderSettings>().is_some());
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
    assert!(route_groups.iter().any(|group| {
        group
            .routes
            .iter()
            .any(|spec| spec.api == acacia_terrain3d_editor::routes::api::EDITOR_SESSION_TERRAIN3D_QUERY)
    }));

    let undoable = registry.entries::<UndoableRoutes>();
    assert!(undoable.iter().any(|group| {
        group
            .0
            .contains(&acacia_terrain3d_editor::routes::api::EDITOR_SESSION_TERRAIN3D_APPLY_BRUSH)
    }));
    assert!(undoable.iter().all(|group| {
        !group
            .0
            .contains(&acacia_terrain3d_editor::routes::api::EDITOR_SESSION_TERRAIN3D_QUERY)
    }));

    let handlers = registry.entries::<PackageRouteHandler>();
    assert!(handlers.iter().any(|handler| handler.package == PACKAGE));

    #[cfg(feature = "world-view")]
    {
        use acacia_editor_host::world_view::extensions::WorldViewExtensionProvider;
        use acacia_editor_host::world_view::stages::WorldViewAppStage;

        assert!(
            registry
                .entries::<WorldViewAppStage>()
                .iter()
                .any(|stage| stage.0.package == PACKAGE)
        );
        let extensions = registry
            .entries::<WorldViewExtensionProvider>()
            .iter()
            .filter(|provider| provider.package == PACKAGE)
            .count();
        assert_eq!(extensions, 2, "world-view registers assets and picking extensions");
    }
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
