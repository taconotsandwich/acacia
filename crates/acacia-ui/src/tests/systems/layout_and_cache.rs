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

    let text_idx = dom.add_text(0, text);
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
        inline_layout: crate::canvas_state::InlineLayoutState::default(),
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
        text_composition: None,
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
fn whitespace_keeps_advance_but_emits_no_raster_quad() {
    let (mut world, entity) = world_with_text_in_container(200.0, "a a");
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);

    let store = world.resource::<UiDocumentStore>();
    let shaped = store
        .get(entity)
        .unwrap()
        .shaped_text
        .get(&text_child_idx())
        .unwrap();
    let space = shaped
        .lines
        .iter()
        .flat_map(|line| &line.glyphs)
        .find(|glyph| glyph.cluster_start == 1 && glyph.cluster_end == 2)
        .expect("space should retain a shaping cluster");
    assert!(space.advance_width > 0.0);
    assert_eq!((space.width, space.height), (0.0, 0.0));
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
                .text()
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
        "acacia.loader.bytes",
        ".acacia/cache/font.bin",
        Some("assets/fonts/first.ttf"),
    );
    catalog.register(
        non_font,
        "acacia.loader.bytes",
        ".acacia/cache/not-font.bin",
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
            "acacia.loader.bytes",
            ".acacia/cache/second-font.bin",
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
    changed_document.dom.nodes[text_child_idx() as usize].kind =
        acacia_ui_core::DomNodeKind::Text("changed text".to_string());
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
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ScaleWithScreenSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution,
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
        },
    )
}
