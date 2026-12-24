use super::*;
use acacia_ui_api::{UIEventId, UIEventPhase};
use acacia_ui_style::LengthPercentageAuto;

#[test]
fn whitespace_keeps_advance_but_emits_no_raster_quad() {
    let (mut world, entity) = world_with_text_in_container(200.0, "a a");
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);

    let text_idx = text_child_idx(&world, entity);
    let store = world.resource::<UIDocumentStore>();
    let shaped = store
        .get(entity)
        .unwrap()
        .shaped_text(&world, text_idx)
        .unwrap();
    let space = shaped
        .lines
        .iter()
        .flat_map(|line| &line.glyphs)
        .find(|glyph| glyph.source_start == 1 && glyph.source_end == 2)
        .expect("space should retain a shaping cluster");
    assert!(space.advance_width > 0.0);
    assert_eq!((space.width, space.height), (0.0, 0.0));
}

#[test]
fn text_wraps_in_narrow_flex_container() {
    // A long string in a narrow container must wrap to multiple lines and
    // stay within the container width; the same string in a wide container
    // stays on one line.
    let long = "the quick brown fox jumps over the lazy dog again and again";

    let (mut narrow_world, narrow_entity) = world_with_text_in_container(60.0, long);
    ui_layout_system(&mut narrow_world);
    let narrow_text = text_child_idx(&narrow_world, narrow_entity);
    let narrow_store = narrow_world.get_resource::<UIDocumentStore>().unwrap();
    let narrow_state = narrow_store.get(narrow_entity).unwrap();
    let narrow_shaped = narrow_state.shaped_text(&narrow_world, narrow_text).unwrap();

    let (mut wide_world, wide_entity) = world_with_text_in_container(2000.0, long);
    ui_layout_system(&mut wide_world);
    let wide_text = text_child_idx(&wide_world, wide_entity);
    let wide_store = wide_world.get_resource::<UIDocumentStore>().unwrap();
    let wide_state = wide_store.get(wide_entity).unwrap();
    let wide_shaped = wide_state.shaped_text(&wide_world, wide_text).unwrap();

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

    let text_idx = text_child_idx(&world, entity);
    let wide_width = {
        let store = world.get_resource::<UIDocumentStore>().unwrap();
        let shaped = store
            .get(entity)
            .unwrap()
            .shaped_text(&world, text_idx)
            .unwrap();
        assert_eq!(shaped.lines.len(), 1, "should start on one line when wide");
        shaped.width
    };

    // Shrink the container and mark the tree dirty (parent resize).
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let root = state.root();
        let (taffy_id, taffy_style) = {
            world
                .get_component_mut::<crate::components::UIComputedStyle>(root)
                .unwrap()
                .computed
                .width = LengthPercentageAuto::Px(60.0);
            let taffy_id = world
                .get::<crate::components::UILayoutState>(root)
                .unwrap()
                .taffy_node
                .unwrap();
            let taffy_style = computed_to_taffy(&state.style(world, root));
            (taffy_id, taffy_style)
        };
        state.layout_tree.set_style(taffy_id, taffy_style);
        state.mark_all_dirty(world, DirtyFlags::LAYOUT_DIRTY);
    });
    ui_layout_system(&mut world);

    let store = world.get_resource::<UIDocumentStore>().unwrap();
    let shaped = store
        .get(entity)
        .unwrap()
        .shaped_text(&world, text_idx)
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

    let text_idx = text_child_idx(&world, entity);
    let cache_len_before = {
        let store = world.get_resource::<UIDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        // The text child should have a cache entry at its final width bucket.
        let views = UIWorldViews::new(&world);
        let view = views.tree(state);
        let final_width = {
            let taffy_id = view.taffy_node(text_idx).unwrap();
            state.layout_tree.layout(taffy_id).width
        };
        let bucket = width_bucket(final_width);
        let style = view.style(text_idx);
        let key = text_measure_key(
            text_idx,
            bucket,
            view.text(text_idx).unwrap(),
            style,
            view.line_height(style, style.font_size),
            style.direction,
            acacia_text::LineOverflow::Clip,
        );
        assert!(
            state.measure_cache.contains_key(&key),
            "final-width shape should be cached at bucket {bucket}"
        );
        let entries_for_text = state
            .measure_cache
            .keys()
            .filter(|key| key.entity == text_idx)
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
    let store = world.get_resource::<UIDocumentStore>().unwrap();
    let state = store.get(entity).unwrap();
    assert_eq!(
        state.measure_cache.len(),
        cache_len_before,
        "clean re-layout should not change the measure cache"
    );
}

fn relabel_root(world: &mut acacia_ecs::World, canvas_entity: acacia_core::Entity, text: &str) {
    let changed = crate::test_support::systems::with_canvas_mut(world, canvas_entity, |world, state| {
        let root = state.root();
        crate::dom::ops::set_text_content(world, state, root, text).unwrap()
    });
    assert!(changed, "writing {text:?} changes the label");
}

#[test]
fn a_label_whose_text_keeps_changing_keeps_only_its_current_shapes() {
    let (mut world, entity) = world_with_text_in_container(60.0, "0");
    ui_layout_system(&mut world);
    for value in 1..=50 {
        relabel_root(&mut world, entity, &value.to_string());
        ui_layout_system(&mut world);
    }
    let state = canvas(&world, entity);
    let texts: std::collections::BTreeSet<&str> =
        state.measure_cache.keys().map(|key| key.text.as_str()).collect();
    assert_eq!(
        texts,
        std::collections::BTreeSet::from(["50"]),
        "the cache holds shapes of texts the label no longer shows"
    );
}

#[test]
fn a_layout_pass_keeps_the_shapes_of_entities_it_did_not_reach() {
    let (mut world, entity) = world_with_text_in_container(60.0, "first");
    ui_layout_system(&mut world);
    let untouched = crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let (key, shaped) = state
            .measure_cache
            .iter()
            .next()
            .map(|(key, shaped)| (key.clone(), shaped.clone()))
            .expect("the first pass shaped the label");
        let untouched = crate::canvas_state::TextMeasureKey {
            entity: world.spawn(),
            ..key
        };
        state.measure_cache.insert(untouched.clone(), shaped);
        untouched
    });

    relabel_root(&mut world, entity, "second");
    ui_layout_system(&mut world);

    let state = canvas(&world, entity);
    assert!(
        state.measure_cache.contains_key(&untouched),
        "a pass that never measured an entity dropped its shape"
    );
    assert!(
        state
            .measure_cache
            .keys()
            .filter(|key| key.entity != untouched.entity)
            .all(|key| key.text == "second"),
        "the relabelled entity kept a shape of its old text"
    );
}

#[test]
fn dirty_same_size_layout_reuses_existing_final_shape() {
    let (mut world, entity) = world_with_text_in_container(60.0, "hello world wrapping text");
    ui_layout_system(&mut world);

    let text_idx = text_child_idx(&world, entity);
    let (shape_ptr_before, key_before) = {
        let store = world.get_resource::<UIDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        let shaped = state.shaped_text(&world, text_idx).unwrap();
        (
            shaped.lines.as_ptr() as usize,
            state
                .shaped_text_key(&world, text_idx)
                .expect("final shape key should be tracked")
                .clone(),
        )
    };

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        state.mark_all_dirty(world, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
    });

    ui_layout_system(&mut world);

    let store = world.get_resource::<UIDocumentStore>().unwrap();
    let state = store.get(entity).unwrap();
    let shaped = state.shaped_text(&world, text_idx).unwrap();
    let shape_ptr_after = shaped.lines.as_ptr() as usize;
    assert_eq!(
        shape_ptr_after, shape_ptr_before,
        "unchanged final-width text shape should stay in place across dirty layout"
    );
    assert_eq!(
        state.shaped_text_key(&world, text_idx).as_deref(),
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

    let text_idx = text_child_idx(&world, entity);
    let first_glyph_x = {
        let store = world.get_resource::<UIDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        assert!(
            state.shaped_text_atlas_key(&world, text_idx).is_some(),
            "first shaping pass should mark atlas resolution"
        );
        state
            .shaped_text(&world, text_idx)
            .unwrap()
            .lines
            .first()
            .unwrap()
            .glyphs
            .first()
            .unwrap()
            .x
    };

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        state.mark_dirty_slot(world, text_idx, DirtyFlags::PAINT_DIRTY);
    });

    ui_text_shaping_system(&mut world);

    let store = world.get_resource::<UIDocumentStore>().unwrap();
    let state = store.get(entity).unwrap();
    let second_glyph_x = state
        .shaped_text(&world, text_idx)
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
fn a_repainted_text_already_in_the_atlas_is_not_marked_changed() {
    let (mut world, entity) = world_with_text_in_container(120.0, "hello world");
    world.insert_resource(GlyphAtlas::new());
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    let text_idx = text_child_idx(&world, entity);
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        state.mark_dirty_slot(world, text_idx, DirtyFlags::PAINT_DIRTY);
    });

    let placed = acacia_ecs::ChangeReader::from_cursor(world.change_cursor());
    ui_text_shaping_system(&mut world);

    let text = acacia_core::ComponentTypeId::of::<crate::components::UITextState>();
    let change = world.component_change_by_id(text_idx, text, world.change_read(&placed));
    assert!(!change.expect("the text is laid out").changed);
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
        "acacia.text.font",
        "caches/builds/font.bin",
        Some("assets/fonts/first.ttf"),
    );
    catalog.register(
        non_font,
        "acacia.loader.bytes",
        "caches/builds/not-font.bin",
        Some("assets/data/not-font.bin"),
    );
    server.add_catalog(catalog);

    let mut world = World::new();
    world.insert_resource(server);
    world.insert_resource(UIFontAssets::new());

    ui_font_asset_sync_system(&mut world);

    {
        let fonts = world.get_resource::<UIFontAssets>().unwrap();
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
        let mut server = world.get_resource_mut::<AssetServer>().unwrap();
        let mut later_catalog = acacia_loader::DevelopmentCatalog::new();
        later_catalog.register(
            second_font,
            "acacia.text.font",
            "caches/builds/second-font.bin",
            Some("assets/fonts/second.otf"),
        );
        server.add_catalog(later_catalog);
    }

    ui_font_asset_sync_system(&mut world);

    let fonts = world.get_resource::<UIFontAssets>().unwrap();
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
        let store = world.get_resource::<UIDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        assert!(
            !state.any_dirty(&world, DirtyFlags::LAYOUT_DIRTY),
            "layout pass should clear layout dirtiness before replacement"
        );
        assert!(
            !state.measure_cache.is_empty(),
            "text layout should populate the measure cache"
        );
        (state.document.as_ref().clone(), state.measure_cache.len())
    };

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let _ = replace_canvas_state_document(world, state, &same_document);
        assert_eq!(
            state.measure_cache.len(),
            cache_len_before,
            "identical runtime snapshots must preserve shaped text cache"
        );
        assert!(
            !state.any_dirty(world, DirtyFlags::LAYOUT_DIRTY),
            "identical runtime snapshots must not dirty layout"
        );
    });

    let mut changed_dom = crate::test_support::fixture_dom(&same_document);
    let text_dom_idx = changed_dom.nodes[changed_dom.root as usize].children[0] as usize;
    changed_dom.nodes[text_dom_idx].kind =
        acacia_ui_core::DomNodeKind::Text("changed text".to_string());
    let changed_document = crate::test_support::from_dom(changed_dom, Vec::new());
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let _ = replace_canvas_state_document(world, state, &changed_document);
        assert!(
            state.measure_cache.is_empty(),
            "changed runtime snapshots rebuild state and clear stale measure cache"
        );
        assert!(
            state.any_dirty(world, DirtyFlags::LAYOUT_DIRTY),
            "changed runtime snapshots must dirty layout"
        );
    });
}
