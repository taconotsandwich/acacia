// The surface a canvas is measured against, and the display it is rasterized
// for, are both facts of the window it is drawn on. Two windows can differ in
// either: a second window of another size projects its canvases through its
// own size, and a second window on another display rasterizes its glyphs at
// its own scale. Nothing here may read the primary window on another window's
// behalf.

/// A world with two windows that agree on nothing: 800x600 on a 1x display,
/// and 1280x720 on a 2x display.
fn two_display_world() -> World {
    let mut world = World::new();
    let mut windows = acacia_window::Windows::from_primary(WindowState {
        width: 800,
        height: 600,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    windows.insert(WindowState {
        id: SECOND_WINDOW,
        width: 2560,
        height: 1440,
        scale_factor: 2.0,
        ..WindowState::default()
    });
    world.insert_resource(windows);
    world.insert_resource(UiFrameContext::default());
    world.insert_resource(UiDocumentStore::new());
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    world.insert_resource(UiDrawList::new());
    world.insert_resource(UiOverlayDrawList::new());
    world.insert_resource(UiScreenCameraDrawList::new());
    world.insert_resource(UiWorldSpaceDrawList::new());
    world
}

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
        crate::canvas::RenderMode::ScreenSpaceOverlay,
        PRIMARY_WINDOW_ID,
        0,
    );
    let on_second = mount_canvas(
        &mut world,
        crate::canvas::RenderMode::ScreenSpaceOverlay,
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

/// Mount a canvas carrying text on `window`.
fn mount_text_canvas(world: &mut World, window: acacia_window::WindowId) -> acacia_core::Entity {
    let document = crate::tests::document(SCALED_TEXT_DOC);
    let state = build_canvas_state_from_doc(
        &document,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: window,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [800.0, 600.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
        },
    );
    let entity = world.spawn();
    world
        .resource_mut::<UiDocumentStore>()
        .insert(entity, state);
    entity
}

#[test]
fn each_window_rasterizes_its_own_glyphs_for_its_own_display() {
    let mut world = two_display_world();
    let on_primary = mount_text_canvas(&mut world, PRIMARY_WINDOW_ID);
    let on_second = mount_text_canvas(&mut world, SECOND_WINDOW);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);

    assert_eq!(canvas(&world, on_primary).atlas_scale, 1.0);
    assert_eq!(
        canvas(&world, on_second).atlas_scale,
        2.0,
        "a canvas on a 2x window rasterizes at 2x, whatever display the first window is on"
    );

    let text = scaled_text_node(&world, on_second);
    let glyphs = shaped_glyphs(&world, on_second, text);
    assert!(
        !glyphs.is_empty(),
        "the fixture must shape glyphs for this test to mean anything"
    );
    for (index, glyph) in glyphs.iter().enumerate() {
        assert!(
            atlas_region(&world, glyph, 2.0).is_some(),
            "glyph {index} of the second window needs a bitmap at that window's physical size"
        );
    }

    // Authored layout is logical, so the two canvases lay out the same text the
    // same way however far apart their displays are.
    let primary_text = scaled_text_node(&world, on_primary);
    assert_eq!(
        shaped_glyphs(&world, on_primary, primary_text)
            .iter()
            .map(|glyph| glyph.advance_width)
            .collect::<Vec<_>>(),
        glyphs
            .iter()
            .map(|glyph| glyph.advance_width)
            .collect::<Vec<_>>(),
        "display scale reaches the atlas and the paint, never the authored layout"
    );
}
