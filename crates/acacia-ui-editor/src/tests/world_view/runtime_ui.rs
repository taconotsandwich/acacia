use super::*;
#[test]
fn runtime_ui_snapshots_remount_the_compiled_asset_and_restore_presentation() {
    crate::initialize_editor_registry();
    let mut renderer = ContributionView::new(160, 90);
    let node_id = Uuid::new_v4();
    let entity = renderer.app.world.spawn();
    let authored = acacia_editor_test_support::ui_documents::document(
        r#"<!DOCTYPE html><html><body><div id="play">old</div></body></html>"#,
    );
    let handle = Handle::<acacia_node::NodeAsset>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, authored);
    renderer.app.world.add_component(entity, screen_space_canvas(handle));
    renderer.entity_to_node.insert(entity, node_id.to_string());
    acacia_ui_mount::systems::canvas_sync::ui_canvas_sync_system(&mut renderer.app.world);

    let document = acacia_editor_test_support::ui_documents::document(
        r#"<!DOCTYPE html><html><body><section><div id="play">new asset</div></section></body></html>"#,
    );
    let mut live_world = acacia_ecs::World::new();
    let live_canvas = live_world.spawn();
    let mut live =
        acacia_ui_mount::MountedUIInstance::mount(&mut live_world, live_canvas, std::sync::Arc::new(document), None);
    let play = live.element_handle(&live_world, "play").unwrap();
    acacia_ui_mount::set_presentation_text(&mut live_world, &mut live, play, "live text").unwrap();
    acacia_ui_mount::set_presentation_class(&mut live_world, &mut live, play, "live", true).unwrap();
    let presentation = acacia_ui_mount::snapshot::capture(&live_world, &live).unwrap();
    renderer
        .apply_runtime_ui_snapshots(&[PlayUICanvasSnapshot { node_id, presentation }])
        .unwrap();

    let store = renderer
        .app
        .world
        .get_resource::<acacia_ui_mount::UIDocumentStore>()
        .unwrap();
    let state = store.get(entity).unwrap();
    assert_eq!(state.ui_document.nodes, live.ui_document.nodes);
    let play = state.element_handle(&renderer.app.world, "play").unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_text(&renderer.app.world, state, play).unwrap(),
        "live text"
    );
    let views = acacia_ui_mount::UIWorldViews::new(&renderer.app.world);
    let view = views.tree(state);
    assert!(
        view.classes(state.resolve(&renderer.app.world, play).unwrap())
            .iter()
            .any(|class| class == "live")
    );
}
