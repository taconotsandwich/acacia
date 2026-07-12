use super::*;
use acacia_ui_style::LengthPercentageAuto;

// -----------------------------------------------------------------------
// Constrained-width text measurement during layout
// -----------------------------------------------------------------------

/// Build a world with a single canvas: a fixed-`width`px column container
/// holding one text child carrying `text`. The container clamps the width
/// at which the text wraps. Font resources are installed so the measure
/// hook can shape.
fn world_with_text_in_container(width: f32, text: &str) -> (World, acacia_core::Entity) {
    let mut dom = DomTree::new(); // root index 0 ("html")
    dom.nodes[0].computed_style.display = Display::Flex;
    dom.nodes[0].computed_style.flex_direction = acacia_ui_style::FlexDirection::Column;
    dom.nodes[0].computed_style.width = LengthPercentageAuto::Px(width);
    dom.nodes[0].computed_style.height = LengthPercentageAuto::Auto;

    let text_idx = dom.add_node(0, "span");
    dom.nodes[text_idx as usize].text_content = Some(text.to_string());
    dom.nodes[text_idx as usize].computed_style.width = LengthPercentageAuto::Auto;
    dom.nodes[text_idx as usize].computed_style.height = LengthPercentageAuto::Auto;

    let mut layout_tree = LayoutTree::new();
    for i in 0..dom.nodes.len() {
        let style = computed_to_taffy(&dom.nodes[i].computed_style);
        let id = layout_tree.add_node(style, i as u32);
        dom.nodes[i].taffy_node = Some(id);
    }
    for i in 0..dom.nodes.len() {
        for &child in &dom.nodes[i].children {
            if let (Some(p), Some(c)) = (
                dom.nodes[i].taffy_node,
                dom.nodes[child as usize].taffy_node,
            ) {
                layout_tree.add_child(p, c);
            }
        }
    }
    for node in &mut dom.nodes {
        node.dirty = DirtyFlags::all();
    }

    let state = UICanvasState {
        dom,
        layout_tree,
        paint_list: PaintList::new(),
        shaped_text: HashMap::new(),
        shaped_text_keys: HashMap::new(),
        shaped_text_atlas_keys: HashMap::new(),
        measure_cache: HashMap::new(),
        stylesheets: Vec::new(),
        inline_stylesheet_count: 0,
        document_key: None,
        external_css_keys: Vec::new(),
        pending_css_keys: Vec::new(),
        css_handles: Vec::new(),
        css_asset_orders: HashMap::new(),
        external_stylesheets: Vec::new(),
        needs_full_rebuild: false,
        last_layout_size: None,
        render_mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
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
        depth_test: false,
        face_camera: false,
        transitions: HashMap::new(),
        geometry_cache: GeometryCache::new(),
        hovered_node: None,
        pressed_node: None,
        focused_node: None,
        caret: 0,
        compositor_opacity: HashMap::new(),
    };

    let mut world = World::new();
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    world.insert_resource(UiDocumentStore::new());
    let entity = world.spawn();
    world
        .get_resource_mut::<UiDocumentStore>()
        .unwrap()
        .insert(entity, state);
    (world, entity)
}

fn text_child_idx() -> u32 {
    1
}

#[test]
fn canvas_sync_reuses_entity_scratch_capacity() {
    let (mut world, _) = world_with_text_in_container(100.0, "scratch");
    let mut scratch = UiCanvasSyncScratch::default();
    scratch.active_entities.reserve(64);
    scratch.stale_entities.reserve(64);
    let active_capacity = scratch.active_entities.capacity();
    let stale_capacity = scratch.stale_entities.capacity();
    world.insert_resource(scratch);

    ui_canvas_sync_system(&mut world);

    let scratch = world
        .get_resource::<UiCanvasSyncScratch>()
        .expect("canvas sync scratch should be restored after the sync pass");
    assert!(scratch.active_entities.is_empty());
    assert!(scratch.stale_entities.is_empty());
    assert!(scratch.active_entities.capacity() >= active_capacity);
    assert!(scratch.stale_entities.capacity() >= stale_capacity);
}

#[test]
fn ui_event_queue_begin_frame_prevents_cross_frame_accumulation() {
    let mut world = World::new();
    world.insert_resource(UiEventQueue::new());
    let canvas = world.spawn();

    for _ in 0..4 {
        ui_event_queue_begin_frame_system(&mut world);
        world.resource_mut::<UiEventQueue>().push(UiEvent {
            event_type: UiEventType::Click,
            canvas,
            dom_index: 0,
            position: [0.0, 0.0],
            delta: [0.0, 0.0],
            button: 0,
        });
        assert_eq!(
            world.resource::<UiEventQueue>().events.len(),
            1,
            "each frame should retain only events enqueued since its begin step"
        );
    }
}

#[test]
fn paint_reuses_overlay_draw_entry_capacity() {
    let (mut world, _) = world_with_text_in_container(100.0, "paint");
    let mut overlay = UiOverlayDrawList::new();
    overlay.entries.reserve(16);
    let capacity = overlay.entries.capacity();
    world.insert_resource(overlay);

    ui_paint_system(&mut world);

    let overlay = world
        .get_resource::<UiOverlayDrawList>()
        .expect("overlay draw list should be restored after paint");
    assert_eq!(overlay.entries.len(), 1);
    assert!(overlay.entries.capacity() >= capacity);
    assert!(world.get_resource::<UiScreenCameraDrawList>().is_none());
    assert!(world.get_resource::<UiWorldSpaceDrawList>().is_none());
}

#[test]
fn paint_does_not_create_missing_draw_entry_lists() {
    let (mut world, _) = world_with_text_in_container(100.0, "paint");

    ui_paint_system(&mut world);

    assert!(world.get_resource::<UiOverlayDrawList>().is_none());
    assert!(world.get_resource::<UiScreenCameraDrawList>().is_none());
    assert!(world.get_resource::<UiWorldSpaceDrawList>().is_none());
}

#[test]
fn text_wraps_in_narrow_flex_container() {
    // A long string in a narrow container must wrap to multiple lines and
    // stay within the container width; the same string in a wide container
    // stays on one line.
    let long = "the quick brown fox jumps over the lazy dog again and again";

    let (mut narrow_world, narrow_entity) = world_with_text_in_container(60.0, long);
    ui_layout_system(&mut narrow_world);
    let narrow_store = narrow_world.get_resource::<UiDocumentStore>().unwrap();
    let narrow_state = narrow_store.get(narrow_entity).unwrap();
    let narrow_shaped = narrow_state.shaped_text.get(&text_child_idx()).unwrap();

    let (mut wide_world, wide_entity) = world_with_text_in_container(2000.0, long);
    ui_layout_system(&mut wide_world);
    let wide_store = wide_world.get_resource::<UiDocumentStore>().unwrap();
    let wide_state = wide_store.get(wide_entity).unwrap();
    let wide_shaped = wide_state.shaped_text.get(&text_child_idx()).unwrap();

    assert_eq!(
        wide_shaped.lines.len(),
        1,
        "text in a wide container should stay on one line"
    );
    assert!(
        narrow_shaped.lines.len() > 1,
        "text in a 60px container should wrap to multiple lines, got {} line(s)",
        narrow_shaped.lines.len()
    );
    assert!(
        narrow_shaped.width <= 60.0 + 0.5,
        "wrapped text width should not exceed the container, got {}",
        narrow_shaped.width
    );
    // Wrapping to N lines makes the node taller than the single-line case.
    assert!(
        narrow_shaped.height > wide_shaped.height,
        "wrapped text should be taller than single-line text ({} vs {})",
        narrow_shaped.height,
        wide_shaped.height
    );
}

#[test]
fn text_reshapes_when_container_resizes() {
    // Lay out once wide (single line), then narrow the container and rerun
    // layout: the stored shape must follow the new constraint and wrap.
    let long = "the quick brown fox jumps over the lazy dog again and again";
    let (mut world, entity) = world_with_text_in_container(2000.0, long);
    ui_layout_system(&mut world);

    let wide_width = {
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let shaped = store
            .get(entity)
            .unwrap()
            .shaped_text
            .get(&text_child_idx())
            .unwrap();
        assert_eq!(shaped.lines.len(), 1, "should start on one line when wide");
        shaped.width
    };

    // Shrink the container and mark the tree dirty (parent resize).
    {
        let store = world.get_resource_mut::<UiDocumentStore>().unwrap();
        let state = store.get_mut(entity).unwrap();
        state.dom.nodes[0].computed_style.width = LengthPercentageAuto::Px(60.0);
        let taffy_id = state.dom.nodes[0].taffy_node.unwrap();
        let taffy_style = computed_to_taffy(&state.dom.nodes[0].computed_style);
        state.layout_tree.set_style(taffy_id, taffy_style);
        for node in &mut state.dom.nodes {
            node.dirty.insert(DirtyFlags::LAYOUT_DIRTY);
        }
    }
    ui_layout_system(&mut world);

    let store = world.get_resource::<UiDocumentStore>().unwrap();
    let shaped = store
        .get(entity)
        .unwrap()
        .shaped_text
        .get(&text_child_idx())
        .unwrap();
    assert!(
        shaped.lines.len() > 1,
        "text should wrap after the container shrank, got {} line(s)",
        shaped.lines.len()
    );
    assert!(
        shaped.width < wide_width,
        "reshaped width ({}) should follow the narrower constraint (was {})",
        shaped.width,
        wide_width
    );
    assert!(
        shaped.width <= 60.0 + 0.5,
        "reshaped width should not exceed the new container width, got {}",
        shaped.width
    );
}

#[test]
fn measure_cache_reuses_shape_for_same_width() {
    // Probing the same node at the same width bucket twice must not produce
    // a second cache entry: assert the cache holds exactly the buckets we
    // expect after a layout pass and that re-running clean layout is a
    // no-op for the cache.
    let (mut world, entity) = world_with_text_in_container(60.0, "hello world wrapping text");
    ui_layout_system(&mut world);

    let cache_len_before = {
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        // The text child should have a cache entry at its final width bucket.
        let final_width = {
            let taffy_id = state.dom.nodes[text_child_idx() as usize]
                .taffy_node
                .unwrap();
            state.layout_tree.layout(taffy_id).width
        };
        let bucket = width_bucket(final_width);
        let key = text_measure_key(
            text_child_idx(),
            bucket,
            state.dom.nodes[text_child_idx() as usize]
                .text_content
                .as_deref()
                .unwrap(),
            &state.dom.nodes[text_child_idx() as usize].computed_style,
        );
        assert!(
            state.measure_cache.contains_key(&key),
            "final-width shape should be cached at bucket {bucket}"
        );
        let entries_for_text = state
            .measure_cache
            .keys()
            .filter(|key| key.node_index == text_child_idx())
            .count();
        // The final reshape reuses the measure bucket (definite width path),
        // so only one bucket is stored for the text node.
        assert_eq!(
            entries_for_text, 1,
            "same final width should reuse the measured bucket, got {entries_for_text} entries"
        );
        state.measure_cache.len()
    };

    // Re-running layout with no dirty nodes leaves the cache untouched.
    ui_layout_system(&mut world);
    let store = world.get_resource::<UiDocumentStore>().unwrap();
    let state = store.get(entity).unwrap();
    assert_eq!(
        state.measure_cache.len(),
        cache_len_before,
        "clean re-layout should not change the measure cache"
    );
}

#[test]
fn dirty_same_size_layout_reuses_existing_final_shape() {
    let (mut world, entity) = world_with_text_in_container(60.0, "hello world wrapping text");
    ui_layout_system(&mut world);

    let (shape_ptr_before, key_before) = {
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        let shaped = state.shaped_text.get(&text_child_idx()).unwrap();
        (
            shaped as *const ShapedText as usize,
            state
                .shaped_text_keys
                .get(&text_child_idx())
                .expect("final shape key should be tracked")
                .clone(),
        )
    };

    {
        let store = world.get_resource_mut::<UiDocumentStore>().unwrap();
        let state = store.get_mut(entity).unwrap();
        for node in &mut state.dom.nodes {
            node.dirty.insert(DirtyFlags::LAYOUT_DIRTY);
            node.dirty.insert(DirtyFlags::PAINT_DIRTY);
        }
    }

    ui_layout_system(&mut world);

    let store = world.get_resource::<UiDocumentStore>().unwrap();
    let state = store.get(entity).unwrap();
    let shaped = state.shaped_text.get(&text_child_idx()).unwrap();
    let shape_ptr_after = shaped as *const ShapedText as usize;
    assert_eq!(
        shape_ptr_after, shape_ptr_before,
        "unchanged final-width text shape should stay in place across dirty layout"
    );
    assert_eq!(
        state.shaped_text_keys.get(&text_child_idx()),
        Some(&key_before),
        "same final-width shape should retain the same cache key"
    );
}

#[test]
fn text_shaping_skips_already_atlas_resolved_shape() {
    let (mut world, entity) = world_with_text_in_container(120.0, "hello world");
    world.insert_resource(GlyphAtlas::new());
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);

    let first_glyph_x = {
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        assert!(
            state.shaped_text_atlas_keys.contains_key(&text_child_idx()),
            "first shaping pass should mark atlas resolution"
        );
        state
            .shaped_text
            .get(&text_child_idx())
            .unwrap()
            .lines
            .first()
            .unwrap()
            .glyphs
            .first()
            .unwrap()
            .x
    };

    {
        let store = world.get_resource_mut::<UiDocumentStore>().unwrap();
        let state = store.get_mut(entity).unwrap();
        state.dom.nodes[text_child_idx() as usize]
            .dirty
            .insert(DirtyFlags::PAINT_DIRTY);
    }

    ui_text_shaping_system(&mut world);

    let store = world.get_resource::<UiDocumentStore>().unwrap();
    let state = store.get(entity).unwrap();
    let second_glyph_x = state
        .shaped_text
        .get(&text_child_idx())
        .unwrap()
        .lines
        .first()
        .unwrap()
        .glyphs
        .first()
        .unwrap()
        .x;
    assert_eq!(
        second_glyph_x, first_glyph_x,
        "re-shaping an already atlas-resolved shape must not reapply glyph offsets"
    );
}

#[test]
fn font_asset_sync_discovers_catalog_fonts_once() {
    let first_font = acacia_core::AssetId::new();
    let non_font = acacia_core::AssetId::new();
    let second_font = acacia_core::AssetId::new();

    let mut server = AssetServer::new();
    let mut catalog = acacia_loader::DevelopmentCatalog::new();
    catalog.register(
        first_font,
        "BinaryAsset",
        ".acacia-cache/font.bin",
        Some("assets/fonts/first.ttf"),
    );
    catalog.register(
        non_font,
        "BinaryAsset",
        ".acacia-cache/not-font.bin",
        Some("assets/data/not-font.bin"),
    );
    server.add_catalog(catalog);

    let mut world = World::new();
    world.insert_resource(server);
    world.insert_resource(UiFontAssets::new());

    ui_font_asset_sync_system(&mut world);

    {
        let fonts = world.get_resource::<UiFontAssets>().unwrap();
        assert!(
            fonts.catalog_scanned,
            "font catalog should be marked scanned"
        );
        assert!(
            fonts.handles.contains_key(&first_font),
            "font entry should be requested"
        );
        assert_eq!(
            fonts.handles.len(),
            1,
            "non-font binary entries should not be requested"
        );
    }

    {
        let server = world.get_resource_mut::<AssetServer>().unwrap();
        let mut later_catalog = acacia_loader::DevelopmentCatalog::new();
        later_catalog.register(
            second_font,
            "BinaryAsset",
            ".acacia-cache/second-font.bin",
            Some("assets/fonts/second.otf"),
        );
        server.add_catalog(later_catalog);
    }

    ui_font_asset_sync_system(&mut world);

    let fonts = world.get_resource::<UiFontAssets>().unwrap();
    assert!(
        !fonts.handles.contains_key(&second_font),
        "font discovery is cached and should not rescan every frame"
    );
    assert_eq!(fonts.handles.len(), 1);
}

#[test]
fn replace_canvas_state_document_skips_identical_runtime_snapshot() {
    let (mut world, entity) = world_with_text_in_container(60.0, "hello world wrapping text");
    ui_layout_system(&mut world);

    let (same_document, cache_len_before) = {
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        assert!(
            !state
                .dom
                .nodes
                .iter()
                .any(|node| node.dirty.contains(DirtyFlags::LAYOUT_DIRTY)),
            "layout pass should clear layout dirtiness before replacement"
        );
        assert!(
            !state.measure_cache.is_empty(),
            "text layout should populate the measure cache"
        );
        (
            crate::document::UIDocument {
                dom: state.dom.clone(),
                stylesheets: state.stylesheets.clone(),
                css_hrefs: Vec::new(),
            },
            state.measure_cache.len(),
        )
    };

    {
        let store = world.get_resource_mut::<UiDocumentStore>().unwrap();
        let state = store.get_mut(entity).unwrap();
        replace_canvas_state_document(state, &same_document);
        assert_eq!(
            state.measure_cache.len(),
            cache_len_before,
            "identical runtime snapshots must preserve shaped text cache"
        );
        assert!(
            !state
                .dom
                .nodes
                .iter()
                .any(|node| node.dirty.contains(DirtyFlags::LAYOUT_DIRTY)),
            "identical runtime snapshots must not dirty layout"
        );
    }

    let mut changed_document = same_document.clone();
    changed_document.dom.nodes[text_child_idx() as usize].text_content =
        Some("changed text".to_string());
    {
        let store = world.get_resource_mut::<UiDocumentStore>().unwrap();
        let state = store.get_mut(entity).unwrap();
        replace_canvas_state_document(state, &changed_document);
        assert!(
            state.measure_cache.is_empty(),
            "changed runtime snapshots rebuild state and clear stale measure cache"
        );
        assert!(
            state
                .dom
                .nodes
                .iter()
                .any(|node| node.dirty.contains(DirtyFlags::LAYOUT_DIRTY)),
            "changed runtime snapshots must dirty layout"
        );
    }
}

fn scaled_overlay_state(reference_resolution: [f32; 2]) -> UICanvasState {
    let document = crate::parse_ui_document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    build_canvas_state_from_doc(
        &document,
        None,
        crate::canvas::RenderMode::ScreenSpaceOverlay,
        CanvasScaleMode::ScaleWithScreenSize,
        PRIMARY_WINDOW_ID,
        0,
        None,
        None,
        reference_resolution,
        CanvasScreenMatchMode::MatchWidthOrHeight,
        0.5,
        100.0,
        [1.0, 1.0],
        false,
        false,
    )
}

#[test]
fn canvas_state_layout_root_follows_dom_root() {
    let mut dom = DomTree::new();
    dom.add_node(0, "head");
    let body = dom.add_node(0, "body");
    dom.root = body;
    let document = crate::document::UIDocument {
        dom,
        stylesheets: Vec::new(),
        css_hrefs: Vec::new(),
    };

    let state = build_canvas_state_from_doc(
        &document,
        None,
        crate::canvas::RenderMode::ScreenSpaceOverlay,
        CanvasScaleMode::ConstantPixelSize,
        PRIMARY_WINDOW_ID,
        0,
        None,
        None,
        [960.0, 540.0],
        CanvasScreenMatchMode::MatchWidthOrHeight,
        0.5,
        100.0,
        [1.0, 1.0],
        false,
        false,
    );

    let root = state
        .layout_tree
        .root()
        .expect("canvas layout tree should have a root");
    assert_eq!(state.layout_tree.node_data(root).dom_index, body);
}

#[test]
fn scaled_overlay_pointer_maps_viewport_position_to_canvas_layout() {
    let state = scaled_overlay_state([1344.0, 768.0]);
    let mut sizes = HashMap::new();
    sizes.insert(PRIMARY_WINDOW_ID, (1024.0, 768.0));

    let mapped = canvas_pointer_position(&state, [512.0, 384.0], &sizes, None, None)
        .expect("pointer should map into screen-space canvas");
    let (layout_width, layout_height) = canvas_layout_size(&state, 1024.0, 768.0);

    assert!((mapped[0] - layout_width * 0.5).abs() < 0.001);
    assert!((mapped[1] - layout_height * 0.5).abs() < 0.001);
    assert!(
        (mapped[0] - 512.0).abs() > 1.0,
        "mismatched aspect ratio must not hit-test in raw viewport coordinates"
    );
}

#[test]
fn overlay_authoring_pointer_maps_preview_rect_to_target_layout() {
    let state = scaled_overlay_state([960.0, 448.0]);
    let camera = acacia_core::Entity::new(42, 0);
    let mut preview = UiScreenCameraAuthoringPreview::default();
    preview.set_main_target(camera, [120, 80, 600, 280], [1920, 896], 2.0);
    let sizes = HashMap::new();

    assert_eq!(
        canvas_viewport_size(&state, &sizes, Some(&preview), &HashMap::new()),
        Some((960.0, 448.0))
    );
    assert_eq!(
        screen_space_rect(&state, 1024.0, 768.0, 2.0, Some([120, 80, 600, 280]), None,),
        Some([120, 80, 600, 280])
    );

    let mapped = canvas_pointer_position(&state, [420.0, 220.0], &sizes, Some(&preview), None)
        .expect("pointer inside authoring rect should map");
    assert!((mapped[0] - 480.0).abs() < 0.001);
    assert!((mapped[1] - 224.0).abs() < 0.001);

    assert!(
        canvas_pointer_position(&state, [100.0, 220.0], &sizes, Some(&preview), None).is_none(),
        "pointer outside authoring rect should not hit the overlay canvas"
    );
}

#[test]
fn screen_camera_authoring_pointer_maps_preview_rect_to_target_layout() {
    let document = crate::parse_ui_document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    let camera = acacia_core::Entity::new(42, 0);
    let state = build_canvas_state_from_doc(
        &document,
        None,
        crate::canvas::RenderMode::ScreenSpaceCamera,
        CanvasScaleMode::ScaleWithScreenSize,
        PRIMARY_WINDOW_ID,
        0,
        Some(camera),
        None,
        [960.0, 448.0],
        CanvasScreenMatchMode::MatchWidthOrHeight,
        0.5,
        100.0,
        [1.0, 1.0],
        false,
        false,
    );
    let mut preview = UiScreenCameraAuthoringPreview::default();
    preview.set_main_target(camera, [120, 80, 600, 280], [1920, 896], 2.0);
    let sizes = HashMap::new();

    let mapped = canvas_pointer_position(&state, [420.0, 220.0], &sizes, Some(&preview), None)
        .expect("pointer inside authoring rect should map");
    assert!((mapped[0] - 480.0).abs() < 0.001);
    assert!((mapped[1] - 224.0).abs() < 0.001);

    assert!(
        canvas_pointer_position(&state, [100.0, 220.0], &sizes, Some(&preview), None).is_none(),
        "pointer outside authoring rect should not hit the canvas"
    );
}

#[test]
fn screen_camera_runtime_pointer_maps_camera_viewport_to_canvas_layout() {
    let document = crate::parse_ui_document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    let camera = acacia_core::Entity::new(42, 0);
    let state = build_canvas_state_from_doc(
        &document,
        None,
        crate::canvas::RenderMode::ScreenSpaceCamera,
        CanvasScaleMode::ScaleWithScreenSize,
        PRIMARY_WINDOW_ID,
        0,
        Some(camera),
        None,
        [500.0, 500.0],
        CanvasScreenMatchMode::MatchWidthOrHeight,
        0.5,
        100.0,
        [1.0, 1.0],
        false,
        false,
    );
    let mut sizes = HashMap::new();
    sizes.insert(PRIMARY_WINDOW_ID, (1000.0, 500.0));

    let mapped = canvas_pointer_position(
        &state,
        [500.0, 250.0],
        &sizes,
        None,
        Some([0.25, 0.0, 0.5, 1.0]),
    )
    .expect("pointer inside runtime camera viewport maps");
    assert!((mapped[0] - 250.0).abs() < 0.001);
    assert!((mapped[1] - 250.0).abs() < 0.001);

    assert!(
        canvas_pointer_position(
            &state,
            [100.0, 250.0],
            &sizes,
            None,
            Some([0.25, 0.0, 0.5, 1.0]),
        )
        .is_none(),
        "pointer outside runtime camera viewport should not hit the canvas"
    );
}

#[test]
fn text_align_offsets_lines_inside_layout_width() {
    assert_eq!(line_text_offset_x(TextAlign::Left, 100.0, 40.0), 0.0);
    assert_eq!(line_text_offset_x(TextAlign::Center, 100.0, 40.0), 30.0);
    assert_eq!(line_text_offset_x(TextAlign::Right, 100.0, 40.0), 60.0);
}

#[test]
fn sprite_image_uvs_rewrite_matching_image_batches() {
    let mut draw_list = UiDrawList::new();
    draw_list.image_instances = vec![
        UiTextInstance {
            position: [0.0, 0.0],
            size: [16.0, 16.0],
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            color: [1.0, 1.0, 1.0, 1.0],
        },
        UiTextInstance {
            position: [16.0, 0.0],
            size: [16.0, 16.0],
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            color: [1.0, 1.0, 1.0, 1.0],
        },
        UiTextInstance {
            position: [32.0, 0.0],
            size: [16.0, 16.0],
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            color: [1.0, 1.0, 1.0, 1.0],
        },
    ];
    draw_list.batches = vec![
        UiBatch {
            kind: BatchKind::Image,
            instance_start: 0,
            instance_count: 2,
            scissor: None,
            image_key: Some("hero".to_string()),
        },
        UiBatch {
            kind: BatchKind::Image,
            instance_start: 2,
            instance_count: 1,
            scissor: None,
            image_key: Some("background".to_string()),
        },
    ];

    let mut sprite_uvs = HashMap::new();
    sprite_uvs.insert(
        "hero".to_string(),
        ResolvedUiImage {
            uv_min: [0.25, 0.5],
            uv_max: [0.5, 0.75],
            size_px: [64.0, 64.0],
        },
    );

    let mut instances = Vec::new();
    resolved_ui_image_instances_into(&draw_list, &sprite_uvs, &mut instances);
    assert_eq!(instances[0].uv_min, [0.25, 0.5]);
    assert_eq!(instances[0].uv_max, [0.5, 0.75]);
    assert_eq!(instances[1].uv_min, [0.25, 0.5]);
    assert_eq!(instances[1].uv_max, [0.5, 0.75]);
    assert_eq!(instances[2].uv_min, [0.0, 0.0]);
    assert_eq!(instances[2].uv_max, [1.0, 1.0]);
}

#[test]
fn ui_image_keys_reuses_seen_scratch() {
    let mut draw_list = UiDrawList::new();
    draw_list.batches = vec![
        UiBatch {
            kind: BatchKind::Image,
            instance_start: 0,
            instance_count: 1,
            scissor: None,
            image_key: Some("hero".to_string()),
        },
        UiBatch {
            kind: BatchKind::Image,
            instance_start: 1,
            instance_count: 1,
            scissor: None,
            image_key: Some("hero".to_string()),
        },
        UiBatch {
            kind: BatchKind::Image,
            instance_start: 2,
            instance_count: 0,
            scissor: None,
            image_key: Some("ignored".to_string()),
        },
        UiBatch {
            kind: BatchKind::Rect,
            instance_start: 0,
            instance_count: 1,
            scissor: None,
            image_key: Some("not-image".to_string()),
        },
        UiBatch {
            kind: BatchKind::Image,
            instance_start: 3,
            instance_count: 1,
            scissor: None,
            image_key: Some("background".to_string()),
        },
    ];
    let mut keys = Vec::new();
    let mut seen = HashSet::new();

    ui_image_keys_into(&draw_list, &mut keys, &mut seen);
    let seen_capacity = seen.capacity();
    assert_eq!(keys, vec!["hero".to_string(), "background".to_string()]);
    assert!(seen_capacity >= 2);
    assert!(seen.is_empty());

    keys.clear();
    ui_image_keys_into(&draw_list, &mut keys, &mut seen);
    assert_eq!(keys, vec!["hero".to_string(), "background".to_string()]);
    assert_eq!(seen.capacity(), seen_capacity);
    assert!(seen.is_empty());
}

// -----------------------------------------------------------------------
// External stylesheet loading
// -----------------------------------------------------------------------

fn empty_doc(css_hrefs: Vec<String>) -> crate::document::UIDocument {
    crate::document::UIDocument {
        dom: DomTree::new(),
        stylesheets: Vec::new(),
        css_hrefs,
    }
}

fn build_test_state(doc: &crate::document::UIDocument, key: Option<&str>) -> UICanvasState {
    build_canvas_state_from_doc(
        doc,
        key,
        crate::canvas::RenderMode::ScreenSpaceOverlay,
        CanvasScaleMode::ConstantPixelSize,
        PRIMARY_WINDOW_ID,
        0,
        None,
        None,
        [960.0, 540.0],
        CanvasScreenMatchMode::MatchWidthOrHeight,
        0.5,
        100.0,
        [1.0, 1.0],
        true,
        false,
    )
}

#[test]
fn transition_system_reuses_empty_node_scratch() {
    let mut world = World::new();
    let entity = world.spawn();
    let doc = empty_doc(Vec::new());
    let mut state = build_test_state(&doc, None);
    state.transitions.insert(
        0,
        vec![transition::TransitionState {
            property: "opacity".to_string(),
            start_value: transition::AnimatableValue::Float(0.0),
            end_value: transition::AnimatableValue::Float(1.0),
            start_time_secs: -1.0,
            duration_secs: 0.1,
            timing_function: acacia_ui_style::property::TimingFunction::Linear,
        }],
    );
    state.transitions.insert(
        99,
        vec![transition::TransitionState {
            property: "opacity".to_string(),
            start_value: transition::AnimatableValue::Float(0.0),
            end_value: transition::AnimatableValue::Float(1.0),
            start_time_secs: -1.0,
            duration_secs: 0.1,
            timing_function: acacia_ui_style::property::TimingFunction::Linear,
        }],
    );
    let mut store = UiDocumentStore::new();
    store.insert(entity, state);
    world.insert_resource(store);
    world.insert_resource(UiTransitionScratch {
        empty_nodes: Vec::with_capacity(8),
    });
    let original_capacity = world
        .get_resource::<UiTransitionScratch>()
        .unwrap()
        .empty_nodes
        .capacity();

    ui_transition_system(&mut world);

    let scratch = world.get_resource::<UiTransitionScratch>().unwrap();
    assert!(scratch.empty_nodes.is_empty());
    assert_eq!(scratch.empty_nodes.capacity(), original_capacity);
    let store = world.get_resource::<UiDocumentStore>().unwrap();
    let state = store.get(entity).unwrap();
    assert!(state.transitions.is_empty());
    assert!(state.dom.nodes[0].dirty.intersects(DirtyFlags::PAINT_DIRTY));
}

#[test]
fn resolve_css_href_joins_relative_to_document_dir() {
    assert_eq!(
        resolve_css_href("ui/menu.html", "theme.css"),
        "ui/theme.css"
    );
    assert_eq!(
        resolve_css_href("ui/menu.html", "styles/theme.css"),
        "ui/styles/theme.css"
    );
    assert_eq!(resolve_css_href("menu.html", "theme.css"), "theme.css");
}

#[test]
fn resolve_css_href_passes_absolute_hrefs_through() {
    assert_eq!(
        resolve_css_href("ui/menu.html", "assets://theme.css"),
        "assets://theme.css"
    );
    assert_eq!(resolve_css_href("ui/menu.html", "/theme.css"), "theme.css");
}

#[test]
fn build_canvas_state_dedups_css_hrefs() {
    let doc = empty_doc(vec![
        "theme.css".to_string(),
        "theme.css".to_string(),
        "other.css".to_string(),
    ]);
    let state = build_test_state(&doc, Some("ui/menu.html"));
    assert_eq!(
        state.pending_css_keys,
        vec!["ui/theme.css".to_string(), "ui/other.css".to_string()],
        "duplicate hrefs should resolve to a single pending key"
    );
}

#[test]
fn build_canvas_state_drops_css_hrefs_without_document_key() {
    let doc = empty_doc(vec!["theme.css".to_string()]);
    let state = build_test_state(&doc, None);
    assert!(
        state.pending_css_keys.is_empty(),
        "unresolvable document key should drop external stylesheet hrefs"
    );
}

#[test]
fn identical_linked_document_replacement_preserves_loaded_state_and_cache() {
    let doc = empty_doc(vec!["theme.css".to_string()]);
    let mut state = build_test_state(&doc, Some("ui/menu.html"));
    state.pending_css_keys.clear();
    state.geometry_cache.insert(0, NodeGeometry::default());

    replace_canvas_state_document(&mut state, &doc);

    assert!(state.geometry_cache.get(0).is_some());
    assert!(state.pending_css_keys.is_empty());
    assert_eq!(state.external_css_keys, vec!["ui/theme.css".to_string()]);
    assert_eq!(state.document_key.as_deref(), Some("ui/menu.html"));
}

#[test]
fn changed_linked_document_replacement_reuses_key_and_requests_relative_css() {
    let original = empty_doc(vec!["old.css".to_string()]);
    let mut state = build_test_state(&original, Some("ui/menu.html"));
    state.pending_css_keys.clear();

    let mut changed = empty_doc(vec!["theme.css".to_string()]);
    changed.dom.nodes[changed.dom.root as usize].text_content = Some("changed".to_string());
    replace_canvas_state_document(&mut state, &changed);

    assert_eq!(state.pending_css_keys, vec!["ui/theme.css".to_string()]);
    assert_eq!(state.external_css_keys, state.pending_css_keys);
    assert_eq!(state.document_key.as_deref(), Some("ui/menu.html"));
}

#[test]
fn authored_css_display_rules_resolve_for_preview_state() {
    let doc = crate::parse_ui_document(
        r#"
            <html>
              <head>
                <style>
                  #play-button { display: flex; }
                  #load-button { display: none; }
                </style>
              </head>
              <body>
                <div id="play-button">PLAY</div>
                <div id="load-button">LOAD</div>
              </body>
            </html>
            "#,
    );
    let mut state = build_test_state(&doc, None);

    resolve_styles_for_canvas(&mut state, 0.0);

    let play = state
        .dom
        .query_selector("#play-button")
        .expect("play button");
    let load = state
        .dom
        .query_selector("#load-button")
        .expect("load button");
    assert_eq!(state.dom.node(play).computed_style.display, Display::Flex);
    assert_eq!(state.dom.node(load).computed_style.display, Display::None);
}

#[test]
fn runtime_style_transition_repaints_nested_absolute_panel() {
    let doc = crate::parse_ui_document(
        r##"
            <html>
              <head>
                <style>
                  html, body, #title-screen, #game-screen, #howto { display: flex; }
                  html, body {
                    width: 100%;
                    height: 100%;
                    margin: 0;
                    padding: 0;
                  }
                  body {
                    flex-direction: column;
                  }
                  #title-screen {
                    width: 100%;
                    height: 100%;
                    position: relative;
                    left: 0px;
                    top: 0px;
                    background-color: #ff0000;
                  }
                  #game-screen {
                    width: 100%;
                    height: 100%;
                    position: absolute;
                    left: -2000px;
                    top: 0px;
                    flex-direction: column;
                  }
                  #howto {
                    width: 100px;
                    height: 50px;
                    position: absolute;
                    left: -2000px;
                    top: 10px;
                    background-color: transparent;
                    background-image: url("project://assets/ui/chrome/instructions.png");
                    color: #373737;
                  }
                </style>
              </head>
              <body>
                <div id="title-screen"></div>
                <div id="game-screen">
                  <div id="howto">How to play</div>
                </div>
              </body>
            </html>
            "##,
    );
    let mut state = build_canvas_state_from_doc(
        &doc,
        None,
        crate::canvas::RenderMode::ScreenSpaceOverlay,
        CanvasScaleMode::ScaleWithScreenSize,
        PRIMARY_WINDOW_ID,
        0,
        None,
        None,
        [1344.0, 768.0],
        CanvasScreenMatchMode::MatchWidthOrHeight,
        0.5,
        100.0,
        [1.0, 1.0],
        true,
        false,
    );
    resolve_styles_for_canvas(&mut state, 0.0);
    let title = state
        .dom
        .query_selector("#title-screen")
        .expect("title screen");
    let game = state
        .dom
        .query_selector("#game-screen")
        .expect("game screen");
    let howto = state.dom.query_selector("#howto").expect("howto");

    set_inline_style_property(&mut state, title, "left", "-2000px");
    set_inline_style_property(&mut state, title, "opacity", "0");
    set_inline_style_property(&mut state, game, "left", "0px");
    set_inline_style_property(&mut state, howto, "left", "253px");
    set_inline_style_property(&mut state, howto, "top", "160px");

    let mut world = World::new();
    world.insert_resource(WindowState {
        width: 2560,
        height: 1440,
        scale_factor: 2.0,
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
    assert!(
            draw_list.image_instances.iter().any(|image| {
                image.position == [253.0, 160.0]
                    && image.size == [100.0, 50.0]
                    && image.color[3] > 0.9
            }),
            "runtime style writes should repaint visible nested image-backed how-to panel, images: {:?}",
            draw_list.image_instances
        );
    assert!(
        draw_list
            .text_instances
            .iter()
            .any(|text| text.position[0] >= 253.0 && text.position[1] >= 160.0),
        "runtime style writes should repaint nested how-to text, text: {:?}",
        draw_list.text_instances
    );
}

#[test]
fn ui_paint_preserves_image_then_child_text_order() {
    let doc = crate::parse_ui_document(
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
        crate::canvas::RenderMode::ScreenSpaceOverlay,
        CanvasScaleMode::ConstantPixelSize,
        PRIMARY_WINDOW_ID,
        0,
        None,
        None,
        [960.0, 540.0],
        CanvasScreenMatchMode::MatchWidthOrHeight,
        0.5,
        100.0,
        [1.0, 1.0],
        true,
        false,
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

fn set_inline_style_property(
    state: &mut UICanvasState,
    node_index: u32,
    property: &str,
    value: &str,
) {
    let attr_name = format!("style:{property}");
    let node = state.dom.node_mut(node_index);
    if let Some((_, existing)) = node
        .attributes
        .iter_mut()
        .find(|(key, _)| key == &attr_name)
    {
        *existing = value.to_owned();
    } else {
        node.attributes.push((attr_name, value.to_owned()));
    }
    state.dom.mark_dirty(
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
    let handle = server.load_from_bytes::<ExternalStylesheet>(css_id, b".x { color: red; }");
    assert_eq!(handle.state(), acacia_loader::HandleState::Loaded);

    let mut world = World::new();
    world.insert_resource(UiDocumentStore::new());

    let entity = world.spawn();
    let doc = empty_doc(Vec::new());
    let mut state = build_test_state(&doc, None);
    // Start with no dirty flags so the restyle dirtying is observable.
    for node in &mut state.dom.nodes {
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
        state
            .dom
            .node(state.dom.root)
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
    let handle = server.load_from_bytes::<ExternalStylesheet>(css_id, b".x { color: red; }");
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
    assert!(reload_handle.reload_with(ExternalStylesheet {
        stylesheet: replacement.clone(),
    }));
    world.send_event(acacia_loader::AssetEvent::Reloaded { id: css_id });
    world.swap_events();

    ui_css_restyle_system(&mut world);

    let state = world.resource::<UiDocumentStore>().get(entity).unwrap();
    assert_eq!(state.stylesheets.len(), 1);
    assert_eq!(
        state.external_stylesheets[mounted_order],
        Some(replacement.clone())
    );
    assert_eq!(state.stylesheets[0], replacement);
    assert!(
        state
            .dom
            .node(state.dom.root)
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
    let handle = server.load_from_bytes::<ExternalStylesheet>(css_id, b".x { color: red; }");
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
        1
    );
    for node in &mut world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .dom
        .nodes
    {
        node.dirty = DirtyFlags::empty();
    }

    assert!(removal_handle.set_missing());
    ui_css_restyle_system(&mut world);

    let state = world.resource::<UiDocumentStore>().get(entity).unwrap();
    assert!(state.stylesheets.is_empty());
    assert!(state.external_stylesheets.iter().all(Option::is_none));
    assert!(state.css_handles.is_empty());
    assert!(
        state
            .dom
            .node(state.dom.root)
            .dirty
            .contains(DirtyFlags::STYLE_DIRTY),
        "removing a mounted external sheet must restyle the canvas"
    );
}

#[test]
fn external_stylesheets_mount_in_authored_order_when_second_loads_first() {
    let first_id = acacia_core::AssetId::new();
    let second_id = acacia_core::AssetId::new();
    let first_handle = acacia_loader::Handle::<ExternalStylesheet>::new(first_id);
    assert!(first_handle.set_loading());

    let mut server = AssetServer::new();
    server.register_loader(crate::css_loader::CssLoader);
    let second_handle =
        server.load_from_bytes::<ExternalStylesheet>(second_id, b".x { color: blue; }");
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
            .stylesheets,
        vec![second_sheet.clone()],
        "the later sheet may render progressively while the first is loading"
    );

    assert!(first_handle.set_loaded(ExternalStylesheet {
        stylesheet: first_sheet.clone(),
    }));
    ui_css_restyle_system(&mut world);

    let state = world.resource::<UiDocumentStore>().get(entity).unwrap();
    assert_eq!(
        state.stylesheets,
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
    let doc = crate::parse_ui_document(html);
    let state = build_canvas_state_from_doc(
        &doc,
        None,
        crate::canvas::RenderMode::ScreenSpaceOverlay,
        CanvasScaleMode::ConstantPixelSize,
        PRIMARY_WINDOW_ID,
        0,
        None,
        None,
        [width as f32, height as f32],
        CanvasScreenMatchMode::MatchWidthOrHeight,
        0.5,
        100.0,
        [1.0, 1.0],
        true,
        false,
    );

    let mut world = World::new();
    world.insert_resource(WindowState {
        width,
        height,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(acacia_window::WindowCommands::default());
    world.insert_resource(UiFrameContext::default());
    world.insert_resource(UiDocumentStore::new());
    world.insert_resource(UiEventQueue::new());
    world.insert_resource(acacia_input::InputResource::new());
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

pub(super) fn node_index(world: &World, entity: acacia_core::Entity, selector: &str) -> u32 {
    world
        .get_resource::<UiDocumentStore>()
        .unwrap()
        .get(entity)
        .unwrap()
        .dom
        .query_selector(selector)
        .unwrap_or_else(|| panic!("selector {selector} should resolve"))
}

fn pointer_frame(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    world
        .resource_mut::<acacia_input::InputResource>()
        .drive_pointer(position, buttons);
    ui_input_system(world);
}

fn type_frame(world: &mut World, position: [f32; 2], typed: &str) {
    {
        let input = world.resource_mut::<acacia_input::InputResource>();
        input.drive_pointer(position, &[] as &[&str]);
        input.raw_state.keyboard.begin_frame();
        input.raw_state.keyboard.push_text(typed);
    }
    ui_input_system(world);
}

fn key_frame(world: &mut World, position: [f32; 2], keys: &[&str]) {
    {
        let input = world.resource_mut::<acacia_input::InputResource>();
        input.drive_pointer(position, &[] as &[&str]);
        input.drive_keyboard_held(keys);
    }
    ui_input_system(world);
}

pub(super) fn canvas(world: &World, entity: acacia_core::Entity) -> &UICanvasState {
    world
        .get_resource::<UiDocumentStore>()
        .unwrap()
        .get(entity)
        .unwrap()
}

fn dispatch_canvas_frame(
    world: &mut World,
    entity: acacia_core::Entity,
    frame: &UiCanvasInputFrame,
) {
    let mut events = world.remove_resource::<UiEventQueue>().unwrap();
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        dispatch_ui_canvas_input(entity, state, frame, &mut events, 0.0);
    }
    world.insert_resource(events);
}

fn canvas_pointer_frame(
    position: [f32; 2],
    pointer_held: bool,
    pointer_down: Option<u8>,
    pointer_up: Option<u8>,
) -> UiCanvasInputFrame {
    UiCanvasInputFrame {
        pointer_held,
        pointer_down,
        pointer_up,
        ..UiCanvasInputFrame::at(position)
    }
}

type UiEventFacts = (UiEventType, u32, [f32; 2], [f32; 2], u8);

fn input_event_facts(world: &World) -> Vec<UiEventFacts> {
    world
        .resource::<UiEventQueue>()
        .events
        .iter()
        .map(|event| {
            (
                event.event_type,
                event.dom_index,
                event.position,
                event.delta,
                event.button,
            )
        })
        .collect()
}

fn assert_canvas_input_parity(
    adapter_world: &World,
    adapter_entity: acacia_core::Entity,
    direct_world: &World,
    direct_entity: acacia_core::Entity,
) {
    let adapter = canvas(adapter_world, adapter_entity);
    let direct = canvas(direct_world, direct_entity);
    assert_eq!(adapter.hovered_node, direct.hovered_node);
    assert_eq!(adapter.pressed_node, direct.pressed_node);
    assert_eq!(adapter.focused_node, direct.focused_node);
    assert_eq!(adapter.caret, direct.caret);
    assert_eq!(adapter.dom.nodes.len(), direct.dom.nodes.len());
    for (adapter_node, direct_node) in adapter.dom.nodes.iter().zip(&direct.dom.nodes) {
        assert_eq!(adapter_node.attributes, direct_node.attributes);
        assert_eq!(adapter_node.text_content, direct_node.text_content);
        assert_eq!(adapter_node.pseudo_state, direct_node.pseudo_state);
        assert_eq!(adapter_node.scroll_offset, direct_node.scroll_offset);
        assert_eq!(adapter_node.computed_style, direct_node.computed_style);
    }
    assert_eq!(
        input_event_facts(adapter_world),
        input_event_facts(direct_world)
    );
}

fn parity_pointer_frame(
    adapter_world: &mut World,
    adapter_entity: acacia_core::Entity,
    direct_world: &mut World,
    direct_entity: acacia_core::Entity,
    position: [f32; 2],
    buttons: &[&str],
    direct_frame: UiCanvasInputFrame,
) {
    pointer_frame(adapter_world, position, buttons);
    dispatch_canvas_frame(direct_world, direct_entity, &direct_frame);
    assert_canvas_input_parity(adapter_world, adapter_entity, direct_world, direct_entity);
}

#[test]
fn canvas_input_dispatch_parity_hover_capture_click_and_pseudo_states() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
button { width: 50px; height: 30px; }
#a:hover { background-color: red; }
#a:active { background-color: blue; }
</style></head><body><button id="a"></button><button id="b"></button></body></html>"#;
    let (mut adapter, adapter_entity) = input_canvas(doc, 200, 100);
    let (mut direct, direct_entity) = input_canvas(doc, 200, 100);
    let a = node_index(&adapter, adapter_entity, "#a");
    let b = node_index(&adapter, adapter_entity, "#b");

    parity_pointer_frame(
        &mut adapter,
        adapter_entity,
        &mut direct,
        direct_entity,
        [10.0, 10.0],
        &[],
        canvas_pointer_frame([10.0, 10.0], false, None, None),
    );
    parity_pointer_frame(
        &mut adapter,
        adapter_entity,
        &mut direct,
        direct_entity,
        [10.0, 10.0],
        &["Left"],
        canvas_pointer_frame([10.0, 10.0], true, Some(0), None),
    );
    assert!(canvas(&direct, direct_entity)
        .dom
        .node(a)
        .pseudo_state
        .contains(acacia_ui_style::PseudoState::HOVER | acacia_ui_style::PseudoState::ACTIVE));

    parity_pointer_frame(
        &mut adapter,
        adapter_entity,
        &mut direct,
        direct_entity,
        [75.0, 10.0],
        &["Left"],
        canvas_pointer_frame([75.0, 10.0], true, None, None),
    );
    assert_eq!(canvas(&direct, direct_entity).pressed_node, Some(a));
    assert!(canvas(&direct, direct_entity)
        .dom
        .node(a)
        .pseudo_state
        .contains(acacia_ui_style::PseudoState::ACTIVE));
    assert!(canvas(&direct, direct_entity)
        .dom
        .node(b)
        .pseudo_state
        .contains(acacia_ui_style::PseudoState::HOVER));

    parity_pointer_frame(
        &mut adapter,
        adapter_entity,
        &mut direct,
        direct_entity,
        [75.0, 10.0],
        &[],
        canvas_pointer_frame([75.0, 10.0], false, None, Some(0)),
    );
    assert!(input_event_facts(&direct)
        .iter()
        .any(|event| { event.0 == UiEventType::PointerUp && event.1 == a }));
    assert!(!input_event_facts(&direct)
        .iter()
        .any(|event| event.0 == UiEventType::Click && event.1 == a));

    parity_pointer_frame(
        &mut adapter,
        adapter_entity,
        &mut direct,
        direct_entity,
        [75.0, 10.0],
        &["Left"],
        canvas_pointer_frame([75.0, 10.0], true, Some(0), None),
    );
    parity_pointer_frame(
        &mut adapter,
        adapter_entity,
        &mut direct,
        direct_entity,
        [75.0, 10.0],
        &[],
        canvas_pointer_frame([75.0, 10.0], false, None, Some(0)),
    );
    assert!(input_event_facts(&direct)
        .iter()
        .any(|event| event.0 == UiEventType::Click && event.1 == b));
}

#[test]
fn canvas_input_dispatch_parity_disabled_control_and_toggle() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
toggle { width: 30px; height: 30px; }
</style></head><body><toggle id="disabled" disabled="true"></toggle><toggle id="enabled"></toggle></body></html>"#;
    let (mut adapter, adapter_entity) = input_canvas(doc, 120, 60);
    let (mut direct, direct_entity) = input_canvas(doc, 120, 60);
    let disabled = node_index(&direct, direct_entity, "#disabled");
    let enabled = node_index(&direct, direct_entity, "#enabled");

    for (buttons, frame) in [
        (
            &["Left"][..],
            canvas_pointer_frame([15.0, 15.0], true, Some(0), None),
        ),
        (
            &[][..],
            canvas_pointer_frame([15.0, 15.0], false, None, Some(0)),
        ),
    ] {
        parity_pointer_frame(
            &mut adapter,
            adapter_entity,
            &mut direct,
            direct_entity,
            [15.0, 15.0],
            buttons,
            frame,
        );
    }
    assert!(!canvas(&direct, direct_entity)
        .dom
        .node(disabled)
        .is_checked());
    assert!(input_event_facts(&direct).iter().all(|event| {
        event.1 != disabled
            || !matches!(
                event.0,
                UiEventType::PointerDown | UiEventType::PointerUp | UiEventType::Click
            )
    }));

    parity_pointer_frame(
        &mut adapter,
        adapter_entity,
        &mut direct,
        direct_entity,
        [45.0, 15.0],
        &["Left"],
        canvas_pointer_frame([45.0, 15.0], true, Some(0), None),
    );
    parity_pointer_frame(
        &mut adapter,
        adapter_entity,
        &mut direct,
        direct_entity,
        [45.0, 15.0],
        &[],
        canvas_pointer_frame([45.0, 15.0], false, None, Some(0)),
    );
    assert!(canvas(&direct, direct_entity)
        .dom
        .node(enabled)
        .is_checked());
}

#[test]
fn canvas_input_dispatch_parity_slider_drag() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 20px; }
</style></head><body><slider id="s" min="10" max="20"></slider></body></html>"#;
    let (mut adapter, adapter_entity) = input_canvas(doc, 200, 80);
    let (mut direct, direct_entity) = input_canvas(doc, 200, 80);
    let slider = node_index(&direct, direct_entity, "#s");

    parity_pointer_frame(
        &mut adapter,
        adapter_entity,
        &mut direct,
        direct_entity,
        [25.0, 10.0],
        &["Left"],
        canvas_pointer_frame([25.0, 10.0], true, Some(0), None),
    );
    parity_pointer_frame(
        &mut adapter,
        adapter_entity,
        &mut direct,
        direct_entity,
        [150.0, 10.0],
        &["Left"],
        canvas_pointer_frame([150.0, 10.0], true, None, None),
    );
    assert_eq!(
        canvas(&direct, direct_entity)
            .dom
            .node(slider)
            .attribute("value"),
        Some("20")
    );
    parity_pointer_frame(
        &mut adapter,
        adapter_entity,
        &mut direct,
        direct_entity,
        [150.0, 10.0],
        &[],
        canvas_pointer_frame([150.0, 10.0], false, None, Some(0)),
    );
    assert!(input_event_facts(&direct)
        .iter()
        .any(|event| { event.0 == UiEventType::PointerUp && event.1 == slider }));
    assert!(!input_event_facts(&direct)
        .iter()
        .any(|event| event.0 == UiEventType::Click && event.1 == slider));
}

#[test]
fn canvas_input_dispatch_parity_text_focus_and_edit() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
#other { width: 40px; height: 28px; }
</style></head><body><input id="f"></input><panel id="other"></panel></body></html>"#;
    let (mut adapter, adapter_entity) = input_canvas(doc, 300, 100);
    let (mut direct, direct_entity) = input_canvas(doc, 300, 100);
    let input = node_index(&direct, direct_entity, "#f");

    parity_pointer_frame(
        &mut adapter,
        adapter_entity,
        &mut direct,
        direct_entity,
        [20.0, 14.0],
        &["Left"],
        canvas_pointer_frame([20.0, 14.0], true, Some(0), None),
    );
    parity_pointer_frame(
        &mut adapter,
        adapter_entity,
        &mut direct,
        direct_entity,
        [20.0, 14.0],
        &[],
        canvas_pointer_frame([20.0, 14.0], false, None, Some(0)),
    );
    assert!(canvas(&direct, direct_entity)
        .dom
        .node(input)
        .pseudo_state
        .contains(acacia_ui_style::PseudoState::FOCUS));

    type_frame(&mut adapter, [20.0, 14.0], "hi");
    dispatch_canvas_frame(
        &mut direct,
        direct_entity,
        &UiCanvasInputFrame {
            committed_text: "hi".to_owned(),
            ..UiCanvasInputFrame::at([20.0, 14.0])
        },
    );
    assert_canvas_input_parity(&adapter, adapter_entity, &direct, direct_entity);

    key_frame(&mut adapter, [20.0, 14.0], &["ArrowLeft", "Backspace"]);
    dispatch_canvas_frame(
        &mut direct,
        direct_entity,
        &UiCanvasInputFrame {
            edit_keys: UiTextEditKeys {
                left: true,
                backspace: true,
                ..UiTextEditKeys::default()
            },
            ..UiCanvasInputFrame::at([20.0, 14.0])
        },
    );
    assert_canvas_input_parity(&adapter, adapter_entity, &direct, direct_entity);
    assert_eq!(
        canvas(&direct, direct_entity)
            .dom
            .node(input)
            .text_content
            .as_deref(),
        Some("i")
    );
    assert_eq!(canvas(&direct, direct_entity).caret, 0);

    parity_pointer_frame(
        &mut adapter,
        adapter_entity,
        &mut direct,
        direct_entity,
        [180.0, 14.0],
        &["Left"],
        canvas_pointer_frame([180.0, 14.0], true, Some(0), None),
    );
    assert_eq!(canvas(&direct, direct_entity).focused_node, None);
}

#[test]
fn canvas_input_dispatch_parity_scroll() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#scroll { width: 100px; height: 40px; overflow: scroll; display: flex; flex-direction: column; }
#content { width: 100px; height: 160px; flex-shrink: 0; }
</style></head><body><div id="scroll"><div id="content"></div></div></body></html>"#;
    let (mut adapter, adapter_entity) = input_canvas(doc, 200, 100);
    let (mut direct, direct_entity) = input_canvas(doc, 200, 100);
    let scroll = node_index(&direct, direct_entity, "#scroll");

    {
        let input = adapter.resource_mut::<acacia_input::InputResource>();
        input.drive_pointer([10.0, 10.0], &[] as &[&str]);
        input.raw_state.mouse.scroll_delta = [0.0, 2.0];
    }
    ui_input_system(&mut adapter);
    dispatch_canvas_frame(
        &mut direct,
        direct_entity,
        &UiCanvasInputFrame {
            wheel_delta: [0.0, 2.0],
            ..UiCanvasInputFrame::at([10.0, 10.0])
        },
    );
    assert_canvas_input_parity(&adapter, adapter_entity, &direct, direct_entity);
    assert!(
        canvas(&direct, direct_entity)
            .dom
            .node(scroll)
            .scroll_offset[1]
            > 0.0
    );
    assert!(input_event_facts(&direct).iter().any(|event| {
        event.0 == UiEventType::Scroll && event.1 == scroll && event.3 == [0.0, 2.0]
    }));
}

const TOGGLE_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 20px; height: 20px; }
</style></head><body><toggle id="t"></toggle></body></html>"#;

#[test]
fn native_toggle_click_flips_checked_state() {
    let (mut world, entity) = input_canvas(TOGGLE_DOC, 200, 200);
    let t = node_index(&world, entity, "#t");
    assert!(!canvas(&world, entity).dom.node(t).is_checked());

    // A click is press then release on the same node.
    pointer_frame(&mut world, [10.0, 10.0], &["Left"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(
        canvas(&world, entity).dom.node(t).is_checked(),
        "click should flip the toggle on"
    );
    assert!(
        canvas(&world, entity)
            .dom
            .node(t)
            .dirty
            .contains(DirtyFlags::PAINT_DIRTY),
        "flipping the toggle should repaint it"
    );

    pointer_frame(&mut world, [10.0, 10.0], &["Left"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(
        !canvas(&world, entity).dom.node(t).is_checked(),
        "a second click should flip the toggle back off"
    );
}

#[test]
fn native_checked_toggle_paints_a_checkmark() {
    let (mut world, _entity) = input_canvas(TOGGLE_DOC, 200, 200);
    // Baseline paint with the toggle unchecked.
    ui_paint_system(&mut world);
    let unchecked_rects = world.resource::<UiDrawList>().rect_instances.len();

    pointer_frame(&mut world, [10.0, 10.0], &["Left"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    ui_paint_system(&mut world);
    let checked_rects = world.resource::<UiDrawList>().rect_instances.len();
    assert!(
        checked_rects > unchecked_rects,
        "a checked toggle should emit an extra checkmark rect ({unchecked_rects} -> {checked_rects})"
    );
}

#[test]
fn native_control_decoration_paints_over_image_backed_box_art() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t {
  width: 24px;
  height: 24px;
  background-image: url("fill.png");
  border-width: 4px;
  border-image: url("frame.png") 4 fill / 4px;
}
</style></head><body><toggle id="t" checked="true"></toggle></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);

    ui_paint_system(&mut world);

    let batches = &world.resource::<UiDrawList>().batches;
    let final_image = batches
        .iter()
        .rposition(|batch| batch.kind == BatchKind::Image)
        .expect("image-backed control should emit image batches");
    let overlay_rect = batches
        .iter()
        .enumerate()
        .skip(final_image + 1)
        .find(|(_, batch)| batch.kind == BatchKind::Rect);
    assert!(
        overlay_rect.is_some(),
        "native control decoration must be batched after background and nine-slice art: {batches:?}"
    );
}

#[test]
fn native_disabled_toggle_ignores_click() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 20px; height: 20px; }
</style></head><body><toggle id="t" disabled="true"></toggle></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let t = node_index(&world, entity, "#t");

    pointer_frame(&mut world, [10.0, 10.0], &["Left"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(
        !canvas(&world, entity).dom.node(t).is_checked(),
        "a disabled toggle must not respond to clicks"
    );
    assert!(
        world
            .resource::<UiEventQueue>()
            .events
            .iter()
            .all(|event| !matches!(
                event.event_type,
                UiEventType::PointerDown | UiEventType::PointerUp | UiEventType::Click
            )),
        "a disabled toggle must not dispatch activation pointer events"
    );
}

#[test]
fn disabled_control_descendant_is_inert_and_does_not_steal_focus() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 80px; height: 24px; }
#b { width: 80px; height: 24px; }
#inner { width: 80px; height: 24px; }
</style></head><body><input id="f"></input><button id="b" disabled="true"><span id="inner">No</span></button></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let input = node_index(&world, entity, "#f");

    pointer_frame(&mut world, [20.0, 12.0], &["Left"]);
    pointer_frame(&mut world, [20.0, 12.0], &[]);
    assert_eq!(canvas(&world, entity).focused_node, Some(input));
    world.resource_mut::<UiEventQueue>().events.clear();

    pointer_frame(&mut world, [100.0, 12.0], &["Left"]);
    pointer_frame(&mut world, [100.0, 12.0], &[]);

    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(input),
        "a disabled subtree must not mutate focus"
    );
    assert!(
        world
            .resource::<UiEventQueue>()
            .events
            .iter()
            .all(|event| !matches!(
                event.event_type,
                UiEventType::PointerDown | UiEventType::PointerUp | UiEventType::Click
            )),
        "a disabled subtree must not dispatch activation pointer events"
    );
}

#[test]
fn native_checked_toggle_restyles_with_checked_rule() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 20px; height: 20px; }
#t:checked { background-color: red; }
</style></head><body><toggle id="t"></toggle></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let t = node_index(&world, entity, "#t");

    // Unchecked: the `:checked` rule does not apply, so the toggle keeps its
    // default (transparent) background.
    assert!(
        canvas(&world, entity)
            .dom
            .node(t)
            .computed_style
            .background_color
            .a
            < 0.01,
        "unchecked toggle should not carry the :checked background"
    );

    // The input pass flips `checked` and resolves the newly dirty style before
    // it returns, so the `:checked` rule is visible in this same frame.
    pointer_frame(&mut world, [10.0, 10.0], &["Left"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(canvas(&world, entity).dom.node(t).is_checked());
    let bg = canvas(&world, entity)
        .dom
        .node(t)
        .computed_style
        .background_color;
    assert!(
        (bg.r - 1.0).abs() < 0.01 && bg.a > 0.99,
        "checked toggle should restyle to the :checked red background, got {bg:?}"
    );

    // Unchecking restyles back to the default (transparent) background.
    pointer_frame(&mut world, [10.0, 10.0], &["Left"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(!canvas(&world, entity).dom.node(t).is_checked());
    assert!(
        canvas(&world, entity)
            .dom
            .node(t)
            .computed_style
            .background_color
            .a
            < 0.01,
        "unchecking should drop the :checked background"
    );
}

#[test]
fn post_input_checked_transition_paints_its_start_value_without_a_jump() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 20px; height: 20px; background-color: transparent; transition: background-color 1s linear; }
#t:checked { background-color: red; }
</style></head><body><toggle id="t"></toggle></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let toggle = node_index(&world, entity, "#t");

    pointer_frame(&mut world, [10.0, 10.0], &["Left"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);

    {
        let state = canvas(&world, entity);
        let background = state.dom.node(toggle).computed_style.background_color;
        assert!(
            background.a < 0.01,
            "a newly detected transition must paint its start value in the interaction frame, got {background:?}"
        );
        assert!(
            state.transitions.contains_key(&toggle),
            "the checked transition should remain active for subsequent frames"
        );
    }

    let mut empty_nodes = Vec::new();
    let state = world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap();
    tick_transitions_for_canvas(state, 0.5, &mut empty_nodes);
    let halfway = state.dom.node(toggle).computed_style.background_color;
    assert!(
        (halfway.r - 0.5).abs() < 0.02 && (halfway.a - 0.5).abs() < 0.02,
        "the transition should advance smoothly from its start on the next tick, got {halfway:?}"
    );
}

#[test]
fn checked_descendant_style_invalidates_cached_paint_geometry() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 40px; height: 20px; }
#inner { width: 20px; height: 20px; }
#t:checked #inner { background-color: red; }
</style></head><body><toggle id="t"><span id="inner"></span></toggle></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let inner = node_index(&world, entity, "#inner");
    ui_paint_system(&mut world);
    assert_eq!(node_rect_count(&world, entity, inner), 0);

    pointer_frame(&mut world, [10.0, 10.0], &["Left"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    ui_paint_system(&mut world);

    assert!(
        node_rect_count(&world, entity, inner) > 0,
        "a descendant restyled by :checked must invalidate its cached paint geometry"
    );
}

fn node_layout(
    world: &World,
    entity: acacia_core::Entity,
    idx: u32,
) -> acacia_ui_layout::LayoutResult {
    let state = canvas(world, entity);
    let taffy_id = state.dom.nodes[idx as usize].taffy_node.unwrap();
    state.layout_tree.layout(taffy_id)
}

fn node_rect_count(world: &World, entity: acacia_core::Entity, idx: u32) -> usize {
    canvas(world, entity)
        .geometry_cache
        .get(idx)
        .map_or(0, |geo| geo.rects.len())
}

#[test]
fn visibility_hidden_paints_nothing_but_holds_layout_space() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#a { width: 30px; height: 20px; background-color: red; visibility: hidden; }
#b { width: 40px; height: 20px; background-color: blue; }
</style></head><body><div id="a"></div><div id="b"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let a = node_index(&world, entity, "#a");
    let b = node_index(&world, entity, "#b");

    // The hidden element paints no geometry despite its background-color...
    assert_eq!(
        node_rect_count(&world, entity, a),
        0,
        "visibility:hidden element must paint no rects"
    );
    // ...while its visible sibling still paints.
    assert!(
        node_rect_count(&world, entity, b) > 0,
        "the visible sibling should still paint its background"
    );

    // Layout space is preserved (unlike display:none): #a keeps its 30px box
    // and pushes #b to x=30 within the flex row.
    assert_eq!(
        node_layout(&world, entity, a).width,
        30.0,
        "a hidden element still occupies its width"
    );
    let b_x = node_layout(&world, entity, b).x;
    assert!(
        (b_x - 30.0).abs() < 0.01,
        "the hidden element holds layout space, pushing the sibling to x=30, got {b_x}"
    );
}

#[test]
fn visibility_hidden_element_is_not_hit_testable() {
    let base = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#a { width: 100px; height: 100px; __VIS__ }
</style></head><body><div id="a"></div></body></html>"#;

    // Visible: a point over #a hits #a.
    let visible = base.replace("__VIS__", "");
    let (world, entity) = input_canvas(&visible, 200, 200);
    let a = node_index(&world, entity, "#a");
    assert_eq!(
        hit_test_canvas_at(canvas(&world, entity), [10.0, 10.0]),
        Some(a),
        "a visible element should be hit"
    );

    // Hidden: the same point no longer hits #a; it falls through to an
    // ancestor, matching CSS `visibility: hidden` non-interactivity.
    let hidden = base.replace("__VIS__", "visibility: hidden;");
    let (world, entity) = input_canvas(&hidden, 200, 200);
    let a = node_index(&world, entity, "#a");
    assert_ne!(
        hit_test_canvas_at(canvas(&world, entity), [10.0, 10.0]),
        Some(a),
        "a visibility:hidden element must not be hit"
    );
}

#[test]
fn visibility_inherits_but_visible_child_reveals_and_stays_interactive() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#parent { width: 100px; height: 40px; display: flex; visibility: hidden; }
#inherited { width: 40px; height: 40px; background-color: red; }
#revealed { width: 40px; height: 40px; background-color: blue; visibility: visible; }
</style></head><body><div id="parent"><div id="inherited"></div><div id="revealed"></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let inherited = node_index(&world, entity, "#inherited");
    let revealed = node_index(&world, entity, "#revealed");

    // The child that inherits `hidden` paints nothing...
    assert_eq!(
        node_rect_count(&world, entity, inherited),
        0,
        "a child inheriting hidden visibility paints nothing"
    );
    // ...while the child that sets `visibility: visible` reveals itself.
    assert!(
        node_rect_count(&world, entity, revealed) > 0,
        "a visibility:visible child of a hidden parent must paint"
    );

    // The revealed child is hit-testable; the inheriting-hidden child is not.
    assert_eq!(
        hit_test_canvas_at(canvas(&world, entity), [60.0, 10.0]),
        Some(revealed),
        "the revealed child should be hit-testable"
    );
    assert_ne!(
        hit_test_canvas_at(canvas(&world, entity), [10.0, 10.0]),
        Some(inherited),
        "the inheriting-hidden child must not be hit"
    );
}

#[test]
fn native_slider_click_on_track_sets_value() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [75.0, 5.0], &["Left"]);
    let value: f32 = canvas(&world, entity)
        .dom
        .node(s)
        .attribute("value")
        .expect("value written")
        .parse()
        .unwrap();
    assert!(
        (value - 0.75).abs() < 1e-3,
        "click at 75% of the track should set value ~0.75, got {value}"
    );
}

#[test]
fn native_slider_drag_clamps_to_range() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s" min="10" max="20"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");

    // Press inside the track at 50%...
    pointer_frame(&mut world, [50.0, 5.0], &["Left"]);
    let mid: f32 = canvas(&world, entity)
        .dom
        .node(s)
        .attribute("value")
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        (mid - 15.0).abs() < 1e-3,
        "midpoint should be 15, got {mid}"
    );

    // ...then drag far past the right edge while held: value clamps to max.
    pointer_frame(&mut world, [500.0, 5.0], &["Left"]);
    let clamped: f32 = canvas(&world, entity)
        .dom
        .node(s)
        .attribute("value")
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        (clamped - 20.0).abs() < 1e-3,
        "dragging past the end should clamp to max 20, got {clamped}"
    );
}

#[test]
fn native_slider_pointer_write_stays_finite_for_extreme_f32_endpoints() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s" min="-3.4e38" max="3.4e38"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let slider = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [25.0, 5.0], &["Left"]);

    let value: f32 = canvas(&world, entity)
        .dom
        .node(slider)
        .attribute("value")
        .expect("pointer interaction should write a slider value")
        .parse()
        .unwrap();
    assert!(
        value.is_finite(),
        "extreme finite endpoints must produce a finite value"
    );
    assert!(
        value < 0.0,
        "a quarter-track pointer should remain within the negative half"
    );
}

#[test]
fn native_text_input_focus_type_edit_and_blur() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
#other { width: 40px; height: 28px; }
</style></head><body><input id="f"></input><panel id="other"></panel></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 200);
    let f = node_index(&world, entity, "#f");

    // Click focuses the input.
    pointer_frame(&mut world, [20.0, 14.0], &["Left"]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(f),
        "clicking the input should focus it"
    );

    // Typing inserts characters and advances the caret.
    type_frame(&mut world, [20.0, 14.0], "hi");
    assert_eq!(
        canvas(&world, entity).dom.node(f).text_content.as_deref(),
        Some("hi")
    );
    assert_eq!(canvas(&world, entity).caret, 2);

    // Backspace deletes before the caret.
    key_frame(&mut world, [20.0, 14.0], &["Backspace"]);
    assert_eq!(
        canvas(&world, entity).dom.node(f).text_content.as_deref(),
        Some("h")
    );
    assert_eq!(canvas(&world, entity).caret, 1);

    // Home moves the caret to the start without changing text.
    key_frame(&mut world, [20.0, 14.0], &["Home"]);
    assert_eq!(canvas(&world, entity).caret, 0);
    assert_eq!(
        canvas(&world, entity).dom.node(f).text_content.as_deref(),
        Some("h")
    );

    // Clicking outside the input blurs it.
    pointer_frame(&mut world, [180.0, 14.0], &["Left"]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        None,
        "clicking outside the input should blur it"
    );
}

#[test]
fn focused_input_blurs_without_mutation_when_it_becomes_disabled() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
</style></head><body><input id="f">seed</input></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 200);
    let input = node_index(&world, entity, "#f");
    let initial_text = canvas(&world, entity).dom.node(input).text_content.clone();
    pointer_frame(&mut world, [20.0, 14.0], &["Left"]);
    assert_eq!(canvas(&world, entity).focused_node, Some(input));

    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .dom
        .node_mut(input)
        .set_attribute("disabled", "true");
    type_frame(&mut world, [20.0, 14.0], "x");

    let state = canvas(&world, entity);
    assert_eq!(state.focused_node, None);
    assert_eq!(state.caret, 0);
    assert_eq!(state.dom.node(input).text_content, initial_text);
}

#[test]
fn native_focus_requests_window_text_input() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
</style></head><body><input id="f"></input></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 300, 200);

    pointer_frame(&mut world, [20.0, 14.0], &["Left"]);
    let enabled = world
        .resource::<acacia_window::WindowCommands>()
        .queue
        .iter()
        .any(|command| {
            matches!(
                command,
                acacia_window::WindowCommand::SetTextInputEnabled { enabled: true, .. }
            )
        });
    assert!(
        enabled,
        "focusing a text input should request window text input"
    );
}

#[test]
fn native_button_click_still_dispatches_click_event() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#b { width: 96px; height: 32px; }
</style></head><body><button id="b">Go</button></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let b = node_index(&world, entity, "#b");

    pointer_frame(&mut world, [40.0, 16.0], &["Left"]);
    pointer_frame(&mut world, [40.0, 16.0], &[]);
    let clicked = world.resource::<UiEventQueue>().events.iter().any(|event| {
        event.event_type == crate::canvas_state::UiEventType::Click && event.dom_index == b
    });
    assert!(
        clicked,
        "a native button click should dispatch a Click event"
    );
}

#[test]
fn native_control_state_resets_on_document_reload() {
    let doc = crate::parse_ui_document(TOGGLE_DOC);
    let mut state = build_canvas_state_from_doc(
        &doc,
        None,
        crate::canvas::RenderMode::ScreenSpaceOverlay,
        CanvasScaleMode::ConstantPixelSize,
        PRIMARY_WINDOW_ID,
        0,
        None,
        None,
        [200.0, 200.0],
        CanvasScreenMatchMode::MatchWidthOrHeight,
        0.5,
        100.0,
        [1.0, 1.0],
        true,
        false,
    );

    // Simulate runtime interaction: the toggle is checked, an input focused.
    let t = state.dom.query_selector("#t").unwrap();
    state.dom.node_mut(t).set_attribute("checked", "true");
    state.focused_node = Some(t);
    state.caret = 3;

    // Reloading from the authored document resets to the authored baseline.
    replace_canvas_state_document(&mut state, &doc);
    let t = state.dom.query_selector("#t").unwrap();
    assert!(
        !state.dom.node(t).is_checked(),
        "reload should reset runtime checked state to authored"
    );
    assert_eq!(state.focused_node, None, "reload should clear focus");
    assert_eq!(state.caret, 0, "reload should reset the caret");
}

// -----------------------------------------------------------------------
// Nine-slice (`border-image`) geometry + source-UV finalization
// -----------------------------------------------------------------------

#[test]
fn ordinary_image_resolution_carries_full_uv_and_natural_size() {
    let image = acacia_image::Image {
        width: 96,
        height: 48,
        format: acacia_image::ImageFormat::Rgba8,
        data: Vec::new(),
        mips: Vec::new(),
    };

    assert_eq!(
        ordinary_image_resolution(&image),
        ResolvedUiImage {
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            size_px: [96.0, 48.0],
        }
    );
}

fn approx(a: f32, b: f32) {
    assert!((a - b).abs() < 1e-4, "expected {b}, got {a}");
}

fn approx_pt(a: [f32; 2], b: [f32; 2]) {
    approx(a[0], b[0]);
    approx(a[1], b[1]);
}

/// A `BorderImage` with uniform pixel slices and `auto` widths (so the
/// destination edge widths equal the pixel slice values).
fn border_image_px(source: &str, slice_px: f32, fill: bool) -> acacia_ui_style::BorderImage {
    use acacia_ui_style::{BorderImageSliceValue, BorderImageWidthValue, Sides};
    acacia_ui_style::BorderImage {
        source: source.to_string(),
        slice: Sides::all(BorderImageSliceValue::Number(slice_px)),
        fill,
        width: Sides::all(BorderImageWidthValue::Auto),
    }
}

#[test]
fn build_nine_slice_emits_row_major_grid() {
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 10.0, true);
    let geo = build_nine_slice(&bi, &style, 0.0, 0.0, 100.0, 80.0, 1.0);

    assert_eq!(geo.key, "panel.png");
    // Pixel slices are carried verbatim into the source descriptor.
    assert_eq!(geo.source.slices, [10.0, 10.0, 10.0, 10.0]);
    assert_eq!(geo.source.percent, [false, false, false, false]);

    // Row-major destination rects for xs=[0,10,90,100], ys=[0,10,70,80].
    let q = &geo.quads;
    approx_pt(q[0].position, [0.0, 0.0]);
    approx_pt(q[0].size, [10.0, 10.0]);
    approx_pt(q[1].position, [10.0, 0.0]);
    approx_pt(q[1].size, [80.0, 10.0]);
    approx_pt(q[2].position, [90.0, 0.0]);
    approx_pt(q[2].size, [10.0, 10.0]);
    approx_pt(q[3].position, [0.0, 10.0]);
    approx_pt(q[3].size, [10.0, 60.0]);
    // center (fill = true) is painted
    approx_pt(q[4].position, [10.0, 10.0]);
    approx_pt(q[4].size, [80.0, 60.0]);
    approx_pt(q[5].position, [90.0, 10.0]);
    approx_pt(q[5].size, [10.0, 60.0]);
    approx_pt(q[6].position, [0.0, 70.0]);
    approx_pt(q[6].size, [10.0, 10.0]);
    approx_pt(q[7].position, [10.0, 70.0]);
    approx_pt(q[7].size, [80.0, 10.0]);
    approx_pt(q[8].position, [90.0, 70.0]);
    approx_pt(q[8].size, [10.0, 10.0]);
}

#[test]
fn build_nine_slice_omits_center_without_fill() {
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 10.0, false);
    let geo = build_nine_slice(&bi, &style, 0.0, 0.0, 100.0, 80.0, 1.0);

    // Center still positioned, but zero-sized so it draws nothing.
    approx_pt(geo.quads[4].position, [10.0, 10.0]);
    approx_pt(geo.quads[4].size, [0.0, 0.0]);
    // Edges/corners unaffected by the missing fill.
    approx_pt(geo.quads[1].size, [80.0, 10.0]);
    approx_pt(geo.quads[3].size, [10.0, 60.0]);
}

#[test]
fn build_nine_slice_shrinks_overlapping_edges() {
    // 10x10 element with 8px slices per side: opposite edges (8 + 8 = 16)
    // exceed the 10px extent, so each is scaled by 10/16 = 0.625 -> 5px.
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 8.0, true);
    let geo = build_nine_slice(&bi, &style, 0.0, 0.0, 10.0, 10.0, 1.0);

    // Corners shrink to 5x5; the middle band collapses to zero.
    approx_pt(geo.quads[0].size, [5.0, 5.0]);
    approx_pt(geo.quads[8].size, [5.0, 5.0]);
    // Top-center: middle column width = xs[2]-xs[1] = 5-5 = 0.
    approx(geo.quads[1].size[0], 0.0);
    approx(geo.quads[1].size[1], 5.0);
    // Bottom-right corner starts at (5, 5).
    approx_pt(geo.quads[8].position, [5.0, 5.0]);
    // Source descriptor is unchanged by destination reduction.
    assert_eq!(geo.source.slices, [8.0, 8.0, 8.0, 8.0]);
}

#[test]
fn build_nine_slice_corner_sizes_are_resize_invariant() {
    // Corner destination sizes depend only on the (pixel) slice widths, not on
    // the element size -- the whole point of nine-slice. Resizing the element
    // must leave the four corner quads identical.
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 12.0, true);
    let small = build_nine_slice(&bi, &style, 0.0, 0.0, 100.0, 80.0, 1.0);
    let large = build_nine_slice(&bi, &style, 0.0, 0.0, 240.0, 160.0, 1.0);

    for &corner in &[0usize, 2, 6, 8] {
        approx_pt(small.quads[corner].size, [12.0, 12.0]);
        approx_pt(large.quads[corner].size, [12.0, 12.0]);
    }
    // Edges do stretch with the element.
    approx(small.quads[1].size[0], 76.0); // 100 - 12 - 12
    approx(large.quads[1].size[0], 216.0); // 240 - 12 - 12
}

#[test]
fn build_nine_slice_propagates_opacity_to_quads() {
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 10.0, true);
    let geo = build_nine_slice(&bi, &style, 0.0, 0.0, 100.0, 80.0, 0.5);
    for q in &geo.quads {
        approx(q.color[3], 0.5);
    }
}

#[test]
fn nine_slice_instance_uvs_maps_full_texture() {
    let resolved = ResolvedUiImage {
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        size_px: [100.0, 100.0],
    };
    let source = acacia_ui_paint::NineSliceSource {
        slices: [10.0, 10.0, 10.0, 10.0],
        percent: [false, false, false, false],
    };
    let uvs = nine_slice_instance_uvs(resolved, &source);

    // Fractions 0.1 -> boundaries [0, 0.1, 0.9, 1].
    approx_pt(uvs[0].0, [0.0, 0.0]);
    approx_pt(uvs[0].1, [0.1, 0.1]);
    approx_pt(uvs[1].0, [0.1, 0.0]);
    approx_pt(uvs[1].1, [0.9, 0.1]);
    approx_pt(uvs[2].0, [0.9, 0.0]);
    approx_pt(uvs[2].1, [1.0, 0.1]);
    approx_pt(uvs[4].0, [0.1, 0.1]);
    approx_pt(uvs[4].1, [0.9, 0.9]);
    approx_pt(uvs[8].0, [0.9, 0.9]);
    approx_pt(uvs[8].1, [1.0, 1.0]);
}

#[test]
fn nine_slice_instance_uvs_maps_into_atlas_subrect() {
    // A 64x64 sprite packed into a quarter of the atlas; 16px slices -> 0.25.
    let resolved = ResolvedUiImage {
        uv_min: [0.25, 0.5],
        uv_max: [0.5, 0.75],
        size_px: [64.0, 64.0],
    };
    let source = acacia_ui_paint::NineSliceSource {
        slices: [16.0, 16.0, 16.0, 16.0],
        percent: [false, false, false, false],
    };
    let uvs = nine_slice_instance_uvs(resolved, &source);

    // ax(t) = 0.25 + 0.25*t, ay(t) = 0.5 + 0.25*t; boundaries at t in {0,.25,.75,1}.
    approx_pt(uvs[0].0, [0.25, 0.5]);
    approx_pt(uvs[0].1, [0.3125, 0.5625]);
    approx_pt(uvs[8].0, [0.4375, 0.6875]);
    approx_pt(uvs[8].1, [0.5, 0.75]);
    // Never escapes the atlas sub-rect.
    for (uv_min, uv_max) in &uvs {
        assert!(uv_min[0] >= 0.25 - 1e-4 && uv_max[0] <= 0.5 + 1e-4);
        assert!(uv_min[1] >= 0.5 - 1e-4 && uv_max[1] <= 0.75 + 1e-4);
    }
}

#[test]
fn nine_slice_instance_uvs_percent_is_size_independent() {
    // Percentage slices do not need the source pixel size: `size_px` is unknown
    // (zero) here yet the fractions still resolve to 25%.
    let resolved = ResolvedUiImage {
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        size_px: [0.0, 0.0],
    };
    let source = acacia_ui_paint::NineSliceSource {
        slices: [25.0, 25.0, 25.0, 25.0],
        percent: [true, true, true, true],
    };
    let uvs = nine_slice_instance_uvs(resolved, &source);
    approx_pt(uvs[0].0, [0.0, 0.0]);
    approx_pt(uvs[0].1, [0.25, 0.25]);
    approx_pt(uvs[4].0, [0.25, 0.25]);
    approx_pt(uvs[4].1, [0.75, 0.75]);
}

#[test]
fn nine_slice_instance_uvs_shrinks_overlapping_source_insets() {
    // 60px slices on a 100px-wide source -> 0.6 each; opposite pair sums to 1.2
    // and is scaled to 0.5 each, collapsing the middle source column.
    let resolved = ResolvedUiImage {
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        size_px: [100.0, 100.0],
    };
    let source = acacia_ui_paint::NineSliceSource {
        slices: [60.0, 60.0, 60.0, 60.0],
        percent: [false, false, false, false],
    };
    let uvs = nine_slice_instance_uvs(resolved, &source);
    // Left column ends at 0.5, right column begins at 0.5: zero-width middle.
    approx(uvs[0].1[0], 0.5);
    approx(uvs[1].0[0], 0.5);
    approx(uvs[1].1[0], 0.5);
    approx(uvs[2].0[0], 0.5);
}
