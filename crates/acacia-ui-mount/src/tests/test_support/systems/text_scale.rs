// -----------------------------------------------------------------------
// Display-scale correct glyph rasterization.
//
// Shaping, layout, and the painted quads are logical: an authored 16px label
// covers the same box whatever display its window is on. Glyph bitmaps are
// not. On a 2x window they are rasterized at 32 physical pixels, so the atlas
// key carries the physical size and the atlas metrics are divided by the scale
// again on the way back into logical paint coordinates. Rasterizing at the
// logical size instead is the blurry-text defect: 1x bitmaps stretched over
// twice as many pixels.
// -----------------------------------------------------------------------

pub const SCALED_TEXT_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#label { display: flex; color: #ffffff; font-size: 16px; line-height: 20px; }
</style></head><body><div id="label">Ag</div></body></html>"#;

/// Entity of the text child under `#label`, which is where its shape lives.
pub fn scaled_text_node(world: &World, entity: acacia_core::Entity) -> acacia_core::Entity {
    let label = node_index(world, entity, "#label");
    let state = canvas(world, entity);
    let views = crate::ecs_dom::UIWorldViews::new(world);
    views
        .tree(&state)
        .direct_text_nodes(label)
        .next()
        .expect("#label should carry a text child")
}

pub fn shaped_glyphs(
    world: &World,
    entity: acacia_core::Entity,
    node: acacia_core::Entity,
) -> Vec<acacia_text::ShapedGlyph> {
    canvas(world, entity)
        .shaped_text(world, node)
        .map(|shape| {
            shape
                .lines
                .iter()
                .flat_map(|line| line.glyphs.iter().copied())
                .collect()
        })
        .unwrap_or_default()
}

pub fn shaped_line_heights(world: &World, entity: acacia_core::Entity, node: acacia_core::Entity) -> Vec<f32> {
    canvas(world, entity)
        .shaped_text(world, node)
        .map(|shape| shape.lines.iter().map(|line| line.line_height).collect())
        .unwrap_or_default()
}

pub fn atlas_region(
    world: &World,
    glyph: &acacia_text::ShapedGlyph,
    target_scale: f32,
) -> Option<acacia_text::AtlasRegion> {
    let (key, _) = glyph.raster_keys(target_scale);
    world.resource::<GlyphAtlas>().lookup(&key).copied()
}

/// Places 3000px capitals until the world's glyph atlas turns one away: at its
/// largest size two of them fit side by side, and no third beside or below
/// them.
pub fn fill_glyph_atlas(world: &mut World) {
    let resources = world.resources();
    let mut fonts = resources.borrow_mut::<FontSystem>().unwrap();
    let mut atlas = resources.borrow_mut::<GlyphAtlas>().unwrap();
    let mut shaper = acacia_text::TextShaper::new(&mut fonts, 3000.0, 3600.0);
    let shaped = shaper.shape(
        &mut fonts,
        &acacia_text::PreparedText::verbatim("ABCDE"),
        acacia_text::TextAttributes::default(),
        f32::INFINITY,
    );
    acacia_text::populate_glyph_atlas(&shaped, &mut fonts, &mut atlas, 1.0);
}

pub fn text_rendering_selects_sdf_for_geometric_precision_and_world_space() {
    let screen_small_doc = r#"<!DOCTYPE html><html><head><style>
        #auto { font-size: 14px; }
        #speed { font-size: 14px; text-rendering: optimizeSpeed; }
        #legible { font-size: 14px; text-rendering: optimizeLegibility; }
        #geo { font-size: 14px; text-rendering: geometricPrecision; }
        #antialiased { font-size: 14px; -webkit-font-smoothing: antialiased; }
        #subpixel { font-size: 14px; -webkit-font-smoothing: subpixel-antialiased; }
        #pixel { font-size: 14px; -webkit-font-smoothing: none; }
        #geo_pixel { font-size: 14px; text-rendering: geometricPrecision; -webkit-font-smoothing: none; }
    </style></head><body>
        <div id="auto">Ag</div><div id="speed">Ag</div><div id="legible">Ag</div>
        <div id="geo">Ag</div><div id="antialiased">Ag</div><div id="subpixel">Ag</div>
        <div id="pixel">Ag</div><div id="geo_pixel">Ag</div>
    </body></html>"#;
    let (screen_world, screen_entity) = input_canvas(screen_small_doc, 200, 180);
    let mode_and_range = |world: &World, entity: acacia_core::Entity, selector: &str| {
        let el = node_index(world, entity, selector);
        let instance = canvas(world, entity);
        let views = crate::ecs_dom::UIWorldViews::new(world);
        let text_node = views.tree(&instance).direct_text_nodes(el).next().unwrap();
        let shape = instance.shaped_text(world, text_node).unwrap();
        (shape.raster_mode, shape.lines[0].glyphs[0].sdf_px_range)
    };
    assert_eq!(
        mode_and_range(&screen_world, screen_entity, "#auto"),
        (acacia_text::GlyphRasterMode::Smooth, 0.0)
    );
    assert_eq!(
        mode_and_range(&screen_world, screen_entity, "#speed"),
        (acacia_text::GlyphRasterMode::Smooth, 0.0)
    );
    assert_eq!(
        mode_and_range(&screen_world, screen_entity, "#legible"),
        (acacia_text::GlyphRasterMode::Smooth, 0.0)
    );
    assert_eq!(
        mode_and_range(&screen_world, screen_entity, "#antialiased"),
        (acacia_text::GlyphRasterMode::Smooth, 0.0)
    );
    assert_eq!(
        mode_and_range(&screen_world, screen_entity, "#subpixel"),
        (acacia_text::GlyphRasterMode::Smooth, 0.0)
    );
    let (geo_mode, geo_range) = mode_and_range(&screen_world, screen_entity, "#geo");
    assert!(
        geo_mode == acacia_text::GlyphRasterMode::Sdf && geo_range > 0.0,
        "geometricPrecision must use SDF"
    );
    assert_eq!(
        mode_and_range(&screen_world, screen_entity, "#pixel"),
        (acacia_text::GlyphRasterMode::Pixel, 0.0)
    );
    assert_eq!(
        mode_and_range(&screen_world, screen_entity, "#geo_pixel"),
        (acacia_text::GlyphRasterMode::Pixel, 0.0),
        "-webkit-font-smoothing: none must win over text-rendering: geometricPrecision"
    );

    let (world_space_world, entity) = input_canvas_with_mode(
        screen_small_doc,
        200,
        180,
        1.0,
        crate::canvas::RenderMode::WorldSpace,
    );
    let (ws_auto, ws_range) = mode_and_range(&world_space_world, entity, "#auto");
    assert!(
        ws_auto == acacia_text::GlyphRasterMode::Sdf && ws_range > 0.0,
        "WorldSpace canvas default text must use SDF"
    );
    assert_eq!(
        mode_and_range(&world_space_world, entity, "#antialiased"),
        mode_and_range(&world_space_world, entity, "#subpixel"),
        "subpixel-antialiased draws identically to antialiased"
    );
    assert_eq!(
        mode_and_range(&world_space_world, entity, "#speed"),
        (acacia_text::GlyphRasterMode::Smooth, 0.0)
    );
    assert_eq!(
        mode_and_range(&world_space_world, entity, "#pixel"),
        (acacia_text::GlyphRasterMode::Pixel, 0.0),
        "-webkit-font-smoothing: none must win over WorldSpace default SDF"
    );
    assert_eq!(
        mode_and_range(&world_space_world, entity, "#geo_pixel"),
        (acacia_text::GlyphRasterMode::Pixel, 0.0),
        "-webkit-font-smoothing: none must win over geometricPrecision on WorldSpace canvases"
    );
}
