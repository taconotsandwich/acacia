// Which window a canvas is drawn on, and what naming a second window does to
// the order the first one draws in. Every mounted canvas paints into one
// shared draw list, whatever window it belongs to; the window it names travels
// on its draw entry, and a render pass draws only the entries naming the
// window being drawn. So the partition carries two claims at once -- what one
// window draws never reaches another, and what a window draws stays in the
// order it was authored in, whatever else is mounted beside it.
//
// The partition landed before this branch (3c1ae9ec81). These are the tests
// its three claims ask for, across all three canvas kinds.

const PARTITION_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#root { width: 100%; height: 100%; background-color: #204080; }
</style></head><body><div id="root"></div></body></html>"#;

/// A world holding two windows of the same size and the three draw lists,
/// with nothing mounted yet.
fn two_window_world() -> World {
    let mut world = World::new();
    let mut windows = acacia_window::Windows::from_primary(WindowState {
        width: 800,
        height: 600,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    windows.insert(WindowState {
        id: SECOND_WINDOW,
        width: 800,
        height: 600,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(windows);
    world.insert_resource(WindowState {
        width: 800,
        height: 600,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    world
}

/// Mount a canvas of `mode` on `window` at `sort_order`. Canvases that state
/// the same sort order are drawn in the order they were mounted, so the order
/// of these calls is the authored order.
fn mount_canvas(
    world: &mut World,
    mode: acacia_ui_mount::canvas::RenderMode,
    window: acacia_window::WindowId,
    sort_order: i16,
) -> acacia_core::Entity {
    let document = acacia_ui_mount::test_support::document(PARTITION_DOC);
    let camera = match mode {
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceCamera => Some(world.spawn()),
        _ => None,
    };
    let entity = world.spawn();
    let state = build_canvas_state_from_doc(
        world,
        entity,
        &document,
        None,
        UICanvasBuildConfig {
            mode,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: window,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(sort_order),
            target_camera: camera,
            world_placement: None,
            reference_resolution: [800.0, 600.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );
    world
        .resource_mut::<UIDocumentStore>()
        .insert(entity, state);
    entity
}

/// Run the frame that fills the draw lists.
fn paint_frame(world: &mut World) {
    ui_frame_context_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_paint_system(world);
}

/// The overlay entries a render pass for `window` would draw, in order. A pass
/// walks the list it is given and skips every entry naming another window, so
/// this is the same walk with the same test.
fn overlay_drawn_for(world: &World, window: acacia_window::WindowId) -> Vec<acacia_core::Entity> {
    world
        .resource::<UIOverlayDrawList>()
        .entries
        .iter()
        .filter(|entry| entry.target_window == window)
        .map(|entry| entry.entity)
        .collect()
}

#[test]
fn every_canvas_kind_carries_the_window_it_was_authored_for() {
    let mut world = two_window_world();
    let overlay = mount_canvas(
        &mut world,
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay,
        SECOND_WINDOW,
        0,
    );
    let camera = mount_canvas(
        &mut world,
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceCamera,
        SECOND_WINDOW,
        0,
    );
    let in_world = mount_canvas(
        &mut world,
        acacia_ui_mount::canvas::RenderMode::WorldSpace,
        SECOND_WINDOW,
        0,
    );
    mount_canvas(
        &mut world,
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay,
        PRIMARY_WINDOW_ID,
        0,
    );
    mount_canvas(
        &mut world,
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceCamera,
        PRIMARY_WINDOW_ID,
        0,
    );
    mount_canvas(
        &mut world,
        acacia_ui_mount::canvas::RenderMode::WorldSpace,
        PRIMARY_WINDOW_ID,
        0,
    );
    paint_frame(&mut world);

    let on_second = |entries: &[acacia_ui_paint::UICanvasDrawEntry]| -> Vec<acacia_core::Entity> {
        entries
            .iter()
            .filter(|entry| entry.target_window == SECOND_WINDOW)
            .map(|entry| entry.entity)
            .collect()
    };
    assert_eq!(
        on_second(&world.resource::<UIOverlayDrawList>().entries),
        vec![overlay],
        "an overlay canvas is drawn on the window it names"
    );
    assert_eq!(
        on_second(&world.resource::<UIScreenCameraDrawList>().entries),
        vec![camera],
        "a camera canvas is drawn on the window it names"
    );
    assert_eq!(
        on_second(&world.resource::<UIWorldSpaceDrawList>().entries),
        vec![in_world],
        "a world-space canvas is drawn on the window it names"
    );

    for list in [
        &world.resource::<UIOverlayDrawList>().entries,
        &world.resource::<UIScreenCameraDrawList>().entries,
        &world.resource::<UIWorldSpaceDrawList>().entries,
    ] {
        assert_eq!(
            list.len(),
            2,
            "each list holds both windows' canvases; the window is chosen when the pass draws"
        );
    }
}

#[test]
fn a_second_window_does_not_disturb_the_order_the_first_one_draws_in() {
    // Authored alone: three overlays on the primary window, the middle one
    // asking to be drawn last.
    let mut alone = two_window_world();
    let first = mount_canvas(
        &mut alone,
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay,
        PRIMARY_WINDOW_ID,
        0,
    );
    let last = mount_canvas(
        &mut alone,
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay,
        PRIMARY_WINDOW_ID,
        5,
    );
    let second = mount_canvas(
        &mut alone,
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay,
        PRIMARY_WINDOW_ID,
        0,
    );
    paint_frame(&mut alone);
    assert_eq!(
        overlay_drawn_for(&alone, PRIMARY_WINDOW_ID),
        vec![first, second, last],
        "sort order decides, and canvases that tie keep the order they were mounted in"
    );

    // The same three, with another window's canvases mounted between them --
    // including one that sorts before everything the primary window draws.
    let mut shared = two_window_world();
    let first = mount_canvas(
        &mut shared,
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay,
        PRIMARY_WINDOW_ID,
        0,
    );
    mount_canvas(
        &mut shared,
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay,
        SECOND_WINDOW,
        -3,
    );
    let last = mount_canvas(
        &mut shared,
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay,
        PRIMARY_WINDOW_ID,
        5,
    );
    mount_canvas(
        &mut shared,
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay,
        SECOND_WINDOW,
        0,
    );
    let second = mount_canvas(
        &mut shared,
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay,
        PRIMARY_WINDOW_ID,
        0,
    );
    paint_frame(&mut shared);
    assert_eq!(
        overlay_drawn_for(&shared, PRIMARY_WINDOW_ID),
        vec![first, second, last],
        "what a window draws is what it authored, in the order it authored it"
    );
}

#[test]
fn each_window_reads_its_own_batches_out_of_the_shared_draw_list() {
    let mut world = two_window_world();
    let on_primary = mount_canvas(
        &mut world,
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay,
        PRIMARY_WINDOW_ID,
        0,
    );
    let on_second = mount_canvas(
        &mut world,
        acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay,
        SECOND_WINDOW,
        0,
    );
    paint_frame(&mut world);

    let entries = &world.resource::<UIOverlayDrawList>().entries;
    let range = |entity: acacia_core::Entity| {
        let entry = entries
            .iter()
            .find(|entry| entry.entity == entity)
            .expect("every mounted canvas leaves an entry");
        entry.batch_start..entry.batch_start + entry.batch_count
    };
    let primary = range(on_primary);
    let second = range(on_second);
    assert!(
        !primary.is_empty() && !second.is_empty(),
        "both canvases paint something"
    );
    assert!(
        primary.end <= second.start || second.end <= primary.start,
        "a window's pass replays its own batch range and nothing else: {primary:?} and {second:?} overlap"
    );
    assert!(
        second.end <= world.resource::<UIDrawList>().batches.len(),
        "both ranges address the one draw list the frame built"
    );
}
