// The surface a canvas is measured against, and the display it is rasterized
// for, are both facts of the window it is drawn on. Two windows can differ in
// either: a second window of another size projects its canvases through its
// own size, and a second window on another display rasterizes its glyphs at
// its own scale. Nothing here may read the primary window on another window's
// behalf.

/// The draw entry `entity` left in the overlay list.
fn overlay_entry(
    world: &World,
    entity: acacia_core::Entity,
) -> acacia_ui_paint::UiCanvasDrawEntry {
    world
        .resource::<UiOverlayDrawList>()
        .entries
        .iter()
        .find(|entry| entry.entity == entity)
        .expect("a mounted canvas leaves an entry")
        .clone()
}

#[test]
fn a_canvas_is_measured_against_the_window_it_is_drawn_on() {
    let mut world = two_display_world();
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

    let primary = overlay_entry(&world, on_primary);
    let second = overlay_entry(&world, on_second);
    assert_eq!(
        primary.layout_size,
        [800.0, 600.0],
        "a canvas drawn in window pixels covers its own window"
    );
    assert_eq!(
        second.layout_size,
        [1280.0, 720.0],
        "the second window is 2560x1440 physical pixels of a 2x display, which is \
         1280x720 logical ones: layout is logical, and it is this window's"
    );
    assert_ne!(
        primary.view_index, second.view_index,
        "the view a canvas is drawn through is built from the size it was measured \
         against, so canvases on differently sized windows cannot share one"
    );
}
