use acacia_core::AssetId;
use acacia_core::AssetState;
use acacia_editor_test_support::ui_fixtures::screen_space_canvas;
use acacia_loader::AssetServer;
use acacia_rendering_editor::viewport::test_support::import_catalog::publish;
use acacia_rendering_editor::viewport::{ViewportError, ViewportRenderer};

#[test]
fn viewport_import_catalog_requires_ui_documents_before_capturing_a_ui_only_world() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let mut renderer = ViewportRenderer::new(64, 64);
    assert!(renderer.gpu_ready());
    let document_id = AssetId::new();
    let document = renderer
        .app
        .world
        .resource::<AssetServer>()
        .load::<acacia_ui_core::CompiledUIDocument>(document_id);
    let entity = renderer.app.world.spawn();
    renderer
        .app
        .world
        .add_component(entity, screen_space_canvas(document.clone()));
    let error = renderer
        .capture_frame(
            acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap_err();
    let ViewportError::UnresolvedCaptureAssets(status) = &error else {
        panic!("a failed UI document holds the capture back: {error}");
    };
    assert_eq!((status.ui_documents, status.failed), (1, 1), "{error}");
    assert_eq!(renderer.completed_readbacks, 0);

    let bytes = acacia_editor_test_support::ui_documents::compiled_bytes(
        "<!DOCTYPE html><html><body><div>ready</div></body></html>",
    );
    publish::<acacia_ui_core::CompiledUIDocument>(project.path(), document_id, &bytes);
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    let pixels = renderer
        .capture_frame(
            acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    assert_eq!(pixels.len(), 64 * 64 * 4);
    assert_eq!(document.state(), AssetState::Loaded);
    assert!(
        renderer
            .app
            .world
            .resource::<acacia_ui_mount::UIDocumentStore>()
            .get(entity)
            .is_some()
    );
}
