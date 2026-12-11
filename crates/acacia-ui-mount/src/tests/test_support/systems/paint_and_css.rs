/// Write one longhand onto a mounted element the way a script does, and mark
/// what a test that skips the restyle pass needs marked.
pub fn set_inline_style_property(
    state: &mut MountedUiInstance,
    node_index: u32,
    property: &str,
    value: &crate::UiPropertyValue,
) {
    let longhand =
        crate::longhand_id(property).expect("test property must be a canonical longhand");
    let mut node = state.live_node_mut(node_index).expect("test node must be live");
    node.write_style(longhand, value, &[])
        .expect("test value must be one the runtime honors");
    node.mark_dirty(DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
}

pub fn external_stylesheets_mount_in_authored_order_when_second_loads_first() {
    let first_id = acacia_core::AssetId::new();
    let second_id = acacia_core::AssetId::new();
    let first_handle = acacia_loader::Handle::<CascadingStyleSheets>::new(first_id);
    assert!(first_handle.set_loading());

    let mut server = AssetServer::new();
    server.register_loader(crate::css_loader::CssLoader);
    let second_handle =
        server.load_from_bytes::<CascadingStyleSheets>(second_id, b".x { color: blue; }");
    let first_sheet = acacia_ui_style::parse_stylesheet(".x { color: red; }").unwrap();
    let second_sheet = second_handle.get().unwrap().stylesheet.clone();

    let mut state = build_test_state(&empty_doc(Vec::new()), None);
    state.external_css_keys = vec!["first.css".to_string(), "second.css".to_string()];
    state.external_stylesheets = vec![None, None];
    state.css_asset_orders.insert(first_id, 0);
    state.css_asset_orders.insert(second_id, 1);
    state.css_handles = vec![first_handle.clone(), second_handle];

    let mut world = World::new();
    world.insert_resource(UiDocumentStore::new());
    let entity = world.spawn();
    world
        .resource_mut::<UiDocumentStore>()
        .insert(entity, state);

    ui_css_restyle_system(&mut world);
    assert_eq!(
        world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .stylesheets[1..],
        vec![second_sheet.clone()],
        "the later sheet may render progressively while the first is loading"
    );

    assert!(first_handle.set_loaded(CascadingStyleSheets {
        stylesheet: first_sheet.clone(),
    }));
    ui_css_restyle_system(&mut world);

    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(
        state.stylesheets[state.inline_stylesheets().count()..],
        vec![first_sheet, second_sheet],
        "loaded sheets must be rebuilt in authored link order, not completion order"
    );
}

// -----------------------------------------------------------------------
// Native control interaction (W14): toggle, slider, text input, button.
// -----------------------------------------------------------------------

/// Build a headless world hosting a single overlay canvas from `html`, with the
/// input/window resources native controls need, then resolve styles, lay out,
/// and shape text so hit-testing and control geometry are ready.
pub fn input_canvas(html: &str, width: u32, height: u32) -> (World, acacia_core::Entity) {
    input_canvas_scaled(html, width, height, 1.0)
}

/// [`input_canvas`] on a window with a display scale factor: `width`/`height`
/// are physical pixels, so the canvas lays out across `width / scale_factor` by
/// `height / scale_factor` logical pixels.
pub fn input_canvas_scaled(
    html: &str,
    width: u32,
    height: u32,
    scale_factor: f64,
) -> (World, acacia_core::Entity) {
    input_canvas_with_mode(
        html,
        width,
        height,
        scale_factor,
        crate::canvas::RenderMode::ScreenSpaceOverlay,
    )
}

/// [`input_canvas_scaled`] with an explicit canvas [`crate::canvas::RenderMode`].
pub fn input_canvas_with_mode(
    html: &str,
    width: u32,
    height: u32,
    scale_factor: f64,
    mode: crate::canvas::RenderMode,
) -> (World, acacia_core::Entity) {
    let logical_width = width as f32 / scale_factor as f32;
    let logical_height = height as f32 / scale_factor as f32;
    let doc = crate::test_support::document(html);
    let state = build_canvas_state_from_doc(
        &doc,
        None,
        UICanvasBuildConfig {
            mode,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [logical_width, logical_height],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );

    let mut world = World::new();
    world.insert_resource(WindowState {
        width,
        height,
        scale_factor,
        ..WindowState::default()
    });
    world.insert_resource(acacia_window::WindowCommands::default());
    world.insert_resource(acacia_window::WindowInputFrames::default());
    world.insert_resource(UiFrameContext::default());
    world.insert_resource(UiDocumentStore::new());
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world.insert_resource(acacia_window::WindowInputFrames::default());
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    world.insert_resource(UiDrawList::new());
    world.insert_resource(UiOverlayDrawList::new());
    world.insert_resource(UiScreenCameraDrawList::new());
    world.insert_resource(UiWorldSpaceDrawList::new());
    let entity = world.spawn();
    world
        .resource_mut::<UiDocumentStore>()
        .insert(entity, state);

    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    (world, entity)
}

pub fn node_index(world: &World, entity: acacia_core::Entity, selector: &str) -> u32 {
    world
        .get_resource::<UiDocumentStore>()
        .unwrap()
        .get(entity)
        .unwrap()
        .dom()
        .query_selector(selector)
        .unwrap_or_else(|| panic!("selector {selector} should resolve"))
}
