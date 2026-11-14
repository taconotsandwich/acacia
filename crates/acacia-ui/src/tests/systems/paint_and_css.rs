#[test]
fn ui_paint_preserves_image_then_child_text_order() {
    let doc = crate::tests::document(
        r##"
            <html>
              <head>
                <style>
                  html, body {
                    display: flex;
                    width: 100%;
                    height: 100%;
                    margin: 0;
                    padding: 0;
                  }
                  #panel {
                    display: flex;
                    width: 160px;
                    height: 48px;
                    background-image: url("project://assets/ui/chrome/panel.png");
                    align-items: center;
                    justify-content: center;
                  }
                  #label {
                    display: flex;
                    color: #ffffff;
                    font-size: 16px;
                    line-height: 20px;
                  }
                </style>
              </head>
              <body>
                <div id="panel">
                  <div id="label">Talk</div>
                </div>
              </body>
            </html>
            "##,
    );
    let state = build_canvas_state_from_doc(
        &doc,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
        },
    );

    let mut world = World::new();
    world.insert_resource(WindowState {
        width: 960,
        height: 540,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(UiFrameContext::default());
    world.insert_resource(UiDocumentStore::new());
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
    ui_paint_system(&mut world);

    let draw_list = world.resource::<UiDrawList>();
    let image_batch = draw_list
        .batches
        .iter()
        .position(|batch| batch.kind == BatchKind::Image)
        .expect("panel background image batch");
    let has_text_after_image = draw_list
        .batches
        .iter()
        .skip(image_batch + 1)
        .any(|batch| batch.kind == BatchKind::Text);
    assert!(
        has_text_after_image,
        "parent background image must paint before child text, batches: {:?}",
        draw_list.batches
    );
}

/// Write one longhand onto a mounted element the way a script does, and mark
/// what a test that skips the restyle pass needs marked.
fn set_inline_style_property(
    state: &mut MountedUiInstance,
    node_index: u32,
    property: &str,
    value: &crate::UiPropertyValue,
) {
    let longhand =
        crate::longhand_id(property).expect("test property must be a canonical longhand");
    state
        .write_style_at(node_index, longhand, value, &[])
        .expect("test value must be one the runtime honors");
    state.mark_dirty(
        node_index,
        DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
    );
}

#[test]
fn css_load_system_drops_unresolvable_pending_key() {
    let mut world = World::new();
    world.insert_resource(UiDocumentStore::new());
    world.insert_resource(AssetServer::new());

    let entity = world.spawn();
    let doc = empty_doc(Vec::new());
    let mut state = build_test_state(&doc, None);
    state.pending_css_keys = vec!["missing/theme.css".to_string()];
    state.pending_css_keys.reserve(4);
    let capacity = state.pending_css_keys.capacity();
    world
        .get_resource_mut::<UiDocumentStore>()
        .unwrap()
        .insert(entity, state);

    ui_css_load_system(&mut world);

    let store = world.get_resource::<UiDocumentStore>().unwrap();
    let state = store.get(entity).unwrap();
    assert!(
        state.pending_css_keys.is_empty(),
        "pending key should be drained even when it cannot be resolved"
    );
    assert_eq!(state.pending_css_keys.capacity(), capacity);
    assert!(
        state.css_handles.is_empty(),
        "no handle should be created for an unresolvable key"
    );
}

#[test]
fn css_restyle_system_appends_loaded_sheet_and_marks_dirty() {
    let mut server = AssetServer::new();
    server.register_loader(crate::css_loader::CssLoader);
    let css_id = acacia_core::AssetId::new();
    let handle = server.load_from_bytes::<CascadingStyleSheets>(css_id, b".x { color: red; }");
    assert_eq!(handle.state(), acacia_loader::HandleState::Loaded);

    let mut world = World::new();
    world.insert_resource(UiDocumentStore::new());

    let entity = world.spawn();
    let doc = empty_doc(Vec::new());
    let mut state = build_test_state(&doc, None);
    // Start with no dirty flags so the restyle dirtying is observable.
    for node in &mut state.nodes {
        node.dirty = DirtyFlags::empty();
    }
    let inline_count = state.stylesheets.len();
    state.css_handles.push(handle);
    world
        .get_resource_mut::<UiDocumentStore>()
        .unwrap()
        .insert(entity, state);

    ui_css_restyle_system(&mut world);

    let store = world.get_resource::<UiDocumentStore>().unwrap();
    let state = store.get(entity).unwrap();
    assert_eq!(
        state.stylesheets.len(),
        inline_count + 1,
        "loaded external sheet should be appended after inline sheets"
    );
    assert_eq!(
        state.css_handles.len(),
        1,
        "loaded handle should remain bound for external stylesheet hot reload"
    );
    assert!(
        state.nodes[state.root() as usize]
            .dirty
            .contains(DirtyFlags::STYLE_DIRTY),
        "root should be marked STYLE_DIRTY so styles re-resolve"
    );
}

#[test]
fn css_restyle_system_replaces_mounted_sheet_after_asset_reload() {
    let mut server = AssetServer::new();
    server.register_loader(crate::css_loader::CssLoader);
    let css_id = acacia_core::AssetId::new();
    let handle = server.load_from_bytes::<CascadingStyleSheets>(css_id, b".x { color: red; }");
    let reload_handle = handle.clone();

    let mut world = World::new();
    world.register_event::<acacia_loader::AssetEvent>();
    world.insert_resource(UiDocumentStore::new());
    let entity = world.spawn();
    let mut state = build_test_state(&empty_doc(Vec::new()), None);
    state.css_handles.push(handle);
    world
        .resource_mut::<UiDocumentStore>()
        .insert(entity, state);

    ui_css_restyle_system(&mut world);
    let mounted_order = *world
        .resource::<UiDocumentStore>()
        .get(entity)
        .unwrap()
        .css_asset_orders
        .get(&css_id)
        .expect("loaded external stylesheet should have a mounted slot");
    let replacement = acacia_ui_style::parse_stylesheet(".x { color: blue; }").unwrap();
    assert!(reload_handle.reload_with(CascadingStyleSheets {
        stylesheet: replacement.clone(),
    }));
    world.send_event(acacia_loader::AssetEvent::Reloaded { id: css_id });
    world.swap_events();

    ui_css_restyle_system(&mut world);

    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(state.stylesheets.len(), state.inline_stylesheet_count + 1);
    assert_eq!(
        state.external_stylesheets[mounted_order],
        Some(replacement.clone())
    );
    assert_eq!(
        state.stylesheets[state.inline_stylesheet_count],
        replacement
    );
    assert!(
        state.nodes[state.root() as usize]
            .dirty
            .contains(DirtyFlags::STYLE_DIRTY),
        "replacing an external sheet should restyle the mounted canvas"
    );
}

#[test]
fn css_restyle_system_unmounts_sheet_when_retained_asset_goes_missing() {
    let mut server = AssetServer::new();
    server.register_loader(crate::css_loader::CssLoader);
    let css_id = acacia_core::AssetId::new();
    let handle = server.load_from_bytes::<CascadingStyleSheets>(css_id, b".x { color: red; }");
    let removal_handle = handle.clone();

    let mut state = build_test_state(&empty_doc(Vec::new()), None);
    state.css_handles.push(handle);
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
            .stylesheets
            .len(),
        2
    );
    for node in &mut world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .nodes
    {
        node.dirty = DirtyFlags::empty();
    }

    assert!(removal_handle.set_missing());
    ui_css_restyle_system(&mut world);

    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(state.stylesheets.len(), state.inline_stylesheet_count);
    assert!(state.external_stylesheets.iter().all(Option::is_none));
    assert!(state.css_handles.is_empty());
    assert!(
        state.nodes[state.root() as usize]
            .dirty
            .contains(DirtyFlags::STYLE_DIRTY),
        "removing a mounted external sheet must restyle the canvas"
    );
}

#[test]
fn external_stylesheets_mount_in_authored_order_when_second_loads_first() {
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
        state.stylesheets[state.inline_stylesheet_count..],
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
pub(super) fn input_canvas(html: &str, width: u32, height: u32) -> (World, acacia_core::Entity) {
    input_canvas_scaled(html, width, height, 1.0)
}

/// [`input_canvas`] on a window with a display scale factor: `width`/`height`
/// are physical pixels, so the canvas lays out across `width / scale_factor` by
/// `height / scale_factor` logical pixels.
pub(super) fn input_canvas_scaled(
    html: &str,
    width: u32,
    height: u32,
    scale_factor: f64,
) -> (World, acacia_core::Entity) {
    let logical_width = width as f32 / scale_factor as f32;
    let logical_height = height as f32 / scale_factor as f32;
    let doc = crate::tests::document(html);
    let state = build_canvas_state_from_doc(
        &doc,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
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
    world.insert_resource(UiActionStream::new());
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

/// Report one pointer frame on the primary window the way a backend does: the
/// cursor sits at `position` and exactly `buttons` are held. Routing reads the
/// window's own pointer set, so this is what a test drives.
pub(super) fn drive_window_pointer(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    // A world with no window frames has no pointer to report: the clipboard
    // tests take the resource away to prove a field keeps text it cannot hand
    // over, and routing reads the frames the same way, through an option.
    let Some(frames) = world.get_resource_mut::<acacia_window::WindowInputFrames>() else {
        return;
    };
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, buttons);
}

/// [`drive_window_pointer`] plus wheel movement inside the same frame. The
/// wheel is a trackpad's pixel delta with the platform's sign: positive moves
/// the content right and down, which scrolls a box back towards its start. It
/// is reported as `Cancelled`, which puts a box where it goes at once rather
/// than gliding there.
pub(super) fn drive_window_wheel(
    world: &mut World,
    position: [f32; 2],
    buttons: &[&str],
    wheel: [f32; 2],
) {
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, buttons);
    frames.drive_wheel(
        PRIMARY_WINDOW_ID,
        acacia_window::WindowWheel {
            unit: acacia_window::WindowWheelUnit::Pixels,
            phase: acacia_window::WindowWheelPhase::Cancelled,
            delta: wheel,
        },
    );
}

pub(super) fn node_index(world: &World, entity: acacia_core::Entity, selector: &str) -> u32 {
    world
        .get_resource::<UiDocumentStore>()
        .unwrap()
        .get(entity)
        .unwrap()
        .dom()
        .query_selector(selector)
        .unwrap_or_else(|| panic!("selector {selector} should resolve"))
}
