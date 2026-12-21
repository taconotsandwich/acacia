const ATLAS_GROWTH_GLYPHS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

fn assert_shape_uses_current_atlas(
    shaped: &acacia_text::ShapedText,
    atlas: &GlyphAtlas,
    scale: f32,
) {
    for glyph in shaped.lines.iter().flat_map(|line| &line.glyphs) {
        if glyph.width == 0.0 || glyph.height == 0.0 {
            continue;
        }
        let (key, _) = glyph.raster_keys(scale);
        let region = atlas.lookup(&key).expect("placed glyph");
        assert_eq!(
            glyph.uv_min,
            [
                region.x as f32 / atlas.width() as f32,
                region.y as f32 / atlas.height() as f32
            ]
        );
        assert_eq!(
            glyph.uv_max,
            [
                (region.x as f32 + region.width as f32) / atlas.width() as f32,
                (region.y as f32 + region.height as f32) / atlas.height() as f32
            ]
        );
    }
}

fn assert_document_uses_current_atlas(world: &World, entity: acacia_core::Entity) {
    let atlas = world.resource::<GlyphAtlas>();
    let state = canvas(world, entity);
    let views = UIWorldViews::new(world);
    let tree = views.tree(&state);
    for node in tree.pre_order() {
        if let Some(shaped) = tree.shaped_text(node) {
            assert_shape_uses_current_atlas(shaped, &atlas, state.atlas_scale);
        }
        for slot in [
            acacia_ui_style::PseudoElement::Before,
            acacia_ui_style::PseudoElement::After,
        ] {
            if let Some(shaped) = state
                .generated
                .get(node, slot)
                .and_then(|generated| generated.shaped.as_ref())
            {
                assert_shape_uses_current_atlas(shaped, &atlas, state.atlas_scale);
            }
        }
    }
}

#[test]
fn world_text_atlas_growth_refreshes_cached_dom_and_generated_glyphs_before_paint() {
    let html = DERIVED_DOC.replace("</body>", "<div id=\"label\">Ag</div></body>");
    let (mut world, entity) = input_canvas(&html, 400, 200);
    ui_paint_system(&mut world);
    let text = scaled_text_node(&world, entity);
    let label = node_index(&world, entity, "#panel");
    let before = painted_quads(&world, entity, text);
    assert!(!before.is_empty());
    let collect_shape_keys = |world: &World| -> Vec<(Entity, acacia_ui_mount::canvas_state::TextMeasureKey)> {
        let state = canvas(world, entity);
        let views = UIWorldViews::new(world);
        let tree = views.tree(&state);
        tree.pre_order()
            .filter_map(|node| tree.shaped_text_key(node).map(|key| (node, key.clone())))
            .collect()
    };
    let (layout, shape_keys, measure_count) = {
        let state = canvas(&world, entity);
        assert!(state
            .generated
            .get(label, acacia_ui_style::PseudoElement::Before)
            .and_then(|generated| generated.shaped.as_ref())
            .is_some());
        (
            state.last_layout_size,
            collect_shape_keys(&world),
            state.measure_cache.len(),
        )
    };
    let initial_width = world.resource::<GlyphAtlas>().width();
    world.register_component::<acacia_render::TextRenderer>("TextRenderer");
    // World text rasterizes at a canonical 64px SDF scale regardless of
    // font_size, so overflowing the 1024x1024 atlas needs ~400 distinct glyphs.
    let world_overflow: String = ('!'..='~')
        .chain('\u{00A1}'..='\u{017F}')
        .chain('\u{2500}'..='\u{256C}')
        .collect();
    for (text, font_size) in [("Early".to_string(), 24.0), (world_overflow, 384.0)] {
        let label = world.spawn();
        world.add_component(
            label,
            acacia_render::TextRenderer {
                text,
                font_size,
                ..Default::default()
            },
        );
    }
    acacia_render::world_text_prepare_system(&mut world);
    ui_paint_system(&mut world);
    assert!(
        world.resource::<GlyphAtlas>().width() > initial_width,
        "world labels must force a real atlas repack"
    );
    assert_document_uses_current_atlas(&world, entity);
    let after = painted_quads(&world, entity, text);
    assert_ne!(
        after, before,
        "cached normalized UVs must change when the atlas grows"
    );
    {
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        assert_eq!(state.last_layout_size, layout);
        assert_eq!(collect_shape_keys(&world), shape_keys);
        assert_eq!(state.measure_cache.len(), measure_count);
        assert!(!views.tree(&state).dirty(text).intersects(DirtyFlags::PAINT_DIRTY));
    }

    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);
    assert_document_uses_current_atlas(&world, entity);
    assert_eq!(
        painted_quads(&world, entity, text),
        after,
        "an unchanged next frame must reuse corrected text geometry"
    );
}

#[test]
fn later_dom_glyphs_refresh_earlier_shapes_when_the_atlas_grows() {
    let html = format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ display: flex; flex-direction: column; }}
#label {{ font-size: 16px; }}
#large {{ font-size: 384px; }}
</style></head><body><div id="label">Ag</div><div id="large">{ATLAS_GROWTH_GLYPHS}</div></body></html>"#
    );
    let (mut world, entity) = input_canvas(&html, 400, 200);
    assert!(
        world.resource::<GlyphAtlas>().width() > 1024,
        "later DOM glyphs must grow the atlas"
    );
    assert_document_uses_current_atlas(&world, entity);
    ui_paint_system(&mut world);
    let text = scaled_text_node(&world, entity);
    let after = painted_quads(&world, entity, text);
    assert!(!after.is_empty());
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);
    assert_eq!(painted_quads(&world, entity, text), after);
}
