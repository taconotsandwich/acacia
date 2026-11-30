use acacia_core::AssetId;
use acacia_ecs::LocalTransform2D;
use acacia_editor::play::PlayUiCanvasSnapshot;
use acacia_editor_test_support::ui_fixtures::screen_space_canvas;
use acacia_editor_test_support::world_view::node_2d;
use acacia_editor_test_support::world_view::test_world;
use acacia_loader::Handle;
use acacia_rendering_editor::viewport::ViewportRenderer;
use glam::Vec2;
use uuid::Uuid;

#[test]
fn runtime_snapshot_applies_transform_and_runtime_ui_document_together() {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(160, 90);
    let node_id = Uuid::new_v4();
    let entity = renderer.app.world.spawn();
    renderer.app.world.assign_specific_id(entity, node_id);
    renderer.world_entities.push(entity);
    renderer.entity_to_node.insert(entity, node_id.to_string());
    renderer
        .app
        .world
        .add_component(entity, LocalTransform2D::identity());

    let authored_doc = acacia_editor_test_support::ui_documents::document(
        r#"<html><body><div id="state">static edit document</div></body></html>"#,
    );
    let handle = Handle::<acacia_ui_core::CompiledUiDocument>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(authored_doc);
    renderer
        .app
        .world
        .add_component(entity, screen_space_canvas(handle));
    acacia_ui_mount::systems::canvas_sync::ui_canvas_sync_system(&mut renderer.app.world);

    let live = test_world(vec![node_2d(node_id, [12.0, 34.0])]);
    let runtime_doc = acacia_editor_test_support::ui_documents::document(
        r#"<html><body><div id="state">runtime composed document</div></body></html>"#,
    );

    renderer
        .apply_runtime_snapshot(
            &live.nodes,
            &[play_ui_canvas_snapshot(node_id, runtime_doc)],
        )
        .expect("runtime snapshot applies");

    let transform = renderer
        .app
        .world
        .get_component::<LocalTransform2D>(entity)
        .expect("runtime transform");
    assert_eq!(transform.position, Vec2::new(12.0, 34.0));

    let store = renderer
        .app
        .world
        .get_resource::<acacia_ui_mount::UiDocumentStore>()
        .expect("UI document store");
    let state = store.get(entity).expect("mounted canvas");
    let node = state
        .resolve(state.element_handle("state").expect("state node"))
        .unwrap();
    assert_eq!(
        state.direct_text_content(node).as_deref(),
        Some("runtime composed document")
    );
}

fn play_ui_canvas_snapshot(
    node_id: Uuid,
    document: acacia_ui_core::CompiledUiDocument,
) -> PlayUiCanvasSnapshot {
    let state = acacia_ui_mount::MountedUiInstance::new(std::sync::Arc::new(document), None);
    PlayUiCanvasSnapshot {
        node_id,
        presentation: acacia_ui_mount::snapshot::capture(&state)
            .expect("capture compiled presentation"),
    }
}
