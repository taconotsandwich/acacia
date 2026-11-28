use super::*;

#[test]
fn runtime_ui_snapshots_remount_the_compiled_asset_and_restore_presentation() {
    let mut renderer = ContributionView::new(160, 90);
    let node_id = Uuid::new_v4();
    let entity = renderer.app.world.spawn();
    let authored = acacia_editor_test_support::ui_documents::document(
        r#"<html><body><div id="play">old</div></body></html>"#,
    );
    let handle = Handle::<acacia_ui_core::CompiledUiDocument>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(authored);
    renderer
        .app
        .world
        .add_component(entity, screen_space_canvas(handle));
    renderer.entity_to_node.insert(entity, node_id.to_string());
    acacia_ui_mount::systems::canvas_sync::ui_canvas_sync_system(&mut renderer.app.world);

    let document = acacia_editor_test_support::ui_documents::document(
        r#"<html><body><section><div id="play">new asset</div></section></body></html>"#,
    );
    let mut live = acacia_ui_mount::MountedUiInstance::new(std::sync::Arc::new(document), None);
    let play = live.element_handle("play").unwrap();
    acacia_ui_mount::set_presentation_text(&mut live, play, "live text").unwrap();
    acacia_ui_mount::set_presentation_class(&mut live, play, "live", true).unwrap();
    let presentation = acacia_ui_mount::snapshot::capture(&live).unwrap();
    renderer
        .apply_runtime_ui_snapshots(&[PlayUiCanvasSnapshot {
            node_id,
            presentation,
        }])
        .unwrap();

    let store = renderer
        .app
        .world
        .get_resource::<acacia_ui_mount::UiDocumentStore>()
        .unwrap();
    let state = store.get(entity).unwrap();
    assert_eq!(state.document.bytes(), live.document.bytes());
    let play = state.element_handle("play").unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_text(state, play).unwrap(),
        "live text"
    );
    assert!(
        state
            .view()
            .classes(state.resolve(play).unwrap())
            .iter()
            .any(|class| class == "live")
    );
}
