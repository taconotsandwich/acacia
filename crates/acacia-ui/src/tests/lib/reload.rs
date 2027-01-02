// -----------------------------------------------------------------------
// Live document hot reload: canvas_sync rebuilds a mounted canvas when its
// bound document asset emits `AssetEvent::Reloaded`. The asset watcher that
// emits those events from file changes is wired separately; here the event is
// injected to prove the sync system responds correctly when one arrives.
// -----------------------------------------------------------------------

fn loaded_document_handle(markup: &str) -> Handle<NodeAsset> {
    let handle = Handle::<NodeAsset>::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, acacia_ui_mount::test_support::document(markup)));
    handle
}

fn overlay_canvas(handle: Handle<NodeAsset>) -> UICanvas {
    UICanvas::default()
        .with_document_id_handle(handle)
        .with_mode(RenderMode::ScreenSpaceOverlay)
        .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
        .with_target_window(PRIMARY_WINDOW_ID)
        .with_sort_layer(SortLayer::new(1))
        .with_sort_order(SortOrder::new(0))
        .with_reference_resolution(Vector2::new(960.0, 540.0))
        .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
        .with_match_width_or_height(0.5)
        .with_pixels_per_unit(100.0)
        .with_world_size(Vector2::new(1.0, 1.0))
        .with_depth_test(false)
        .with_face_camera(false)
}

/// Build a world with one overlay canvas mounted from `markup`, with the
/// `AssetEvent` queue registered so reload events can be delivered. Returns the
/// world, the canvas entity, and the document handle (for `reload_with`).
fn world_with_mounted_canvas(
    markup: &str,
) -> (
    acacia_ecs::World,
    acacia_core::Entity,
    Handle<NodeAsset>,
) {
    let mut world = acacia_ecs::World::new();
    world.register_event::<AssetEvent>();
    world.register_component::<UICanvas>("UICanvas");
    world.insert_resource(UIDocumentStore::new());

    let handle = loaded_document_handle(markup);
    let entity = world.spawn();
    world.add_component(entity, overlay_canvas(handle.clone()));

    // First pass mounts the canvas: state is built from the loaded document.
    ui_canvas_sync_system(&mut world);
    (world, entity, handle)
}

/// Queue a reload event and swap it into the front buffer so the next sync pass
/// reads it this frame, mirroring the runtime's double-buffered event flow.
fn deliver_reload_event(world: &mut acacia_ecs::World, id: AssetId) {
    world.send_event(AssetEvent::Reloaded { id });
    world.swap_events();
}

fn canvas_element_text(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    selector: &str,
) -> Option<String> {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity)?;
    let idx = state.query_selector(world, selector)?;
    state.direct_text_content(world, idx)
}

fn seed_geometry_cache(world: &mut acacia_ecs::World, entity: acacia_core::Entity) {
    let mut store = world.resource_mut::<UIDocumentStore>();
    let state = store.get_mut(entity).expect("canvas should be mounted");
    let root = state.root();
    state.geometry_cache.insert(root, NodeGeometry::default());
}

#[test]
fn bound_document_reload_rebuilds_canvas_from_new_content() {
    let (mut world, entity, handle) = world_with_mounted_canvas(r#"<div id="label">old</div>"#);
    assert_eq!(
        canvas_element_text(&world, entity, "#label").as_deref(),
        Some("old"),
        "canvas mounts with the initial document content"
    );

    // A rebuild clears cached geometry; seed an entry so we can prove it ran.
    seed_geometry_cache(&mut world, entity);

    assert!(acacia_loader::engine::handle_reload_with(
        &handle,
        acacia_ui_mount::test_support::document(r#"<div id="label">new</div>"#),
    ));
    deliver_reload_event(&mut world, handle.id());
    ui_canvas_sync_system(&mut world);

    assert_eq!(
        canvas_element_text(&world, entity, "#label").as_deref(),
        Some("new"),
        "reloading the bound document rebuilds the canvas DOM from the new file content"
    );
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    assert!(
        state.geometry_cache.get(state.root()).is_none(),
        "a content change rebuilds the canvas and clears stale cached geometry"
    );
}

#[test]
fn unrelated_asset_reload_leaves_canvas_untouched() {
    let (mut world, entity, handle) = world_with_mounted_canvas(r#"<div id="label">stable</div>"#);
    seed_geometry_cache(&mut world, entity);

    // Swap genuinely different content onto the handle, then fire a reload for a
    // DIFFERENT asset id. The canvas binds a different id, so it must ignore it.
    assert!(acacia_loader::engine::handle_reload_with(
        &handle,
        acacia_ui_mount::test_support::document(r#"<div id="label">changed</div>"#),
    ));
    let unrelated = AssetId::new();
    assert_ne!(unrelated, handle.id());
    deliver_reload_event(&mut world, unrelated);
    ui_canvas_sync_system(&mut world);

    assert_eq!(
        canvas_element_text(&world, entity, "#label").as_deref(),
        Some("stable"),
        "an unrelated asset reload must not rebuild the canvas"
    );
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    assert!(
        state.geometry_cache.get(state.root()).is_some(),
        "an unrelated asset reload must not churn the canvas or clear its caches"
    );
}

#[test]
fn identical_document_reload_preserves_canvas_caches() {
    let markup = concat!(
        "<style>",
        "html, body { margin: 0; padding: 0; width: 100px; height: 100px; } ",
        "#scroller { width: 100px; height: 100px; overflow: scroll; } ",
        "#label { height: 200px; }",
        "</style>",
        r#"<div id="scroller"><div id="label">same</div></div>"#,
    );
    let (mut world, entity, handle) = world_with_mounted_canvas(markup);
    world.insert_resource(acacia_ui_mount::systems::UIFrameContext::default());
    world.insert_resource(WindowState {
        width: 100,
        height: 100,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    acacia_ui_mount::systems::ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    seed_geometry_cache(&mut world, entity);
    // Where the reader had scrolled to and what the pointer was over is this
    // mount's own state, not the document's: an identical document is no reason
    // to lose it.
    let scroller = UIDocumentStore::with_instance_mut(&mut world, entity, |world, state| {
        let scroller = state.query_selector(world, "#scroller").expect("scroller");
        acacia_ui_mount::systems::scroll::scroll_to(world, state, scroller, [0.0, 32.0])
            .expect("scroller should scroll");
        state.set_pseudo_state(world, scroller, acacia_ui_style::PseudoState::HOVER);
        state.hovered_node = Some(scroller);
        scroller
    })
    .expect("canvas should be mounted");

    // Reload the bound document with byte-identical content and fire its reload
    // event. Per `replace_canvas_state_document`'s contract, identical content
    // is a no-op that preserves caches rather than churning the DOM arena.
    assert!(acacia_loader::engine::handle_reload_with(&handle, acacia_ui_mount::test_support::document(markup)));
    deliver_reload_event(&mut world, handle.id());
    ui_canvas_sync_system(&mut world);

    assert_eq!(
        canvas_element_text(&world, entity, "#label").as_deref(),
        Some("same"),
        "identical reload keeps the same content"
    );
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    assert!(
        state.geometry_cache.get(state.root()).is_some(),
        "an identical document reload must preserve cached geometry (no rebuild)"
    );
    let views = acacia_ui_mount::UIWorldViews::new(&world);
    let view = views.tree(state);
    assert_eq!(view.scroll_offset(scroller), [0.0, 32.0]);
    assert!(
        view.pseudo_state(scroller)
            .contains(acacia_ui_style::PseudoState::HOVER)
    );
    assert_eq!(state.hovered_node, Some(scroller));
}

#[test]
fn disabling_a_canvas_unmounts_it_and_enabling_mounts_it_again() {
    let (mut world, entity, _handle) =
        world_with_mounted_canvas(r#"<!DOCTYPE html><html><body><div id="a">hi</div></body></html>"#);
    assert!(world.resource::<UIDocumentStore>().get(entity).is_some());

    world.set_active(entity, false);
    ui_canvas_sync_system(&mut world);
    assert!(world.resource::<UIDocumentStore>().get(entity).is_none());

    world.set_active(entity, true);
    ui_canvas_sync_system(&mut world);
    assert_eq!(
        canvas_element_text(&world, entity, "#a").as_deref(),
        Some("hi")
    );
}
