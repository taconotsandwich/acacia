//! A document, a script draw list and world text share one glyph atlas. A draw
//! list fills it after world text was placed in the same frame; whatever each
//! of them paints must sample the same glyph texels as before, in that frame,
//! in the frame after the atlas empties, and from then on.

use super::*;
use acacia_ui_api::UIDrawKind;
use acacia_ui_mount::UIDrawItem;
use acacia_ui_mount::components::UILayoutState;
use acacia_ui_mount::test_support::systems::draw_list::{WHITE, item, replace};

const SHARED_ATLAS_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#label { display: flex; font-size: 16px; line-height: 20px; }
canvas { display: block; width: 100px; height: 40px; }
</style></head><body><div id="label">Ag</div><canvas id="small"></canvas><canvas id="large"></canvas></body></html>"#;

/// 3000px capitals: at the atlas's largest size two fit side by side and no
/// third beside or below them.
fn large_text(text: &str) -> Vec<UIDrawItem> {
    let mut large = item(UIDrawKind::Text, [0.0; 4], WHITE, text);
    large.font_size = 3000.0;
    vec![large]
}

/// The atlas texels a glyph quad samples.
fn texels(atlas: &GlyphAtlas, uv_min: [f32; 2], uv_max: [f32; 2]) -> Vec<u8> {
    let (width, height) = (atlas.width() as f32, atlas.height() as f32);
    let column = |u: f32| (u * width).round() as usize;
    let row = |v: f32| (v * height).round() as usize;
    let (left, right) = (column(uv_min[0]), column(uv_max[0]));
    (row(uv_min[1])..row(uv_max[1]))
        .flat_map(|y| {
            let start = y * atlas.width() as usize;
            atlas.data()[start + left..start + right].iter().copied()
        })
        .collect()
}

/// What the document's label, the small draw list and the world text sample,
/// one bitmap per painted glyph.
fn painted_texels(world: &World, entity: Entity, label: Entity, small: Entity) -> [Vec<Vec<u8>>; 3] {
    let atlas = world.resource::<GlyphAtlas>();
    let document = painted_quads(world, entity, label)
        .iter()
        .filter(|quad| quad[2] > 0.0 && quad[3] > 0.0)
        .map(|quad| texels(&atlas, [quad[4], quad[5]], [quad[6], quad[7]]))
        .collect();
    let layout = world.get::<UILayoutState>(small).unwrap();
    let shapes = layout.draw_list.as_deref().unwrap().shapes.as_ref().unwrap();
    let draw_list = shapes
        .text
        .iter()
        .flatten()
        .flat_map(|shaped| shaped.lines.iter().flat_map(|line| &line.glyphs))
        .filter(|glyph| glyph.width > 0.0 && glyph.height > 0.0)
        .map(|glyph| texels(&atlas, glyph.uv_min, glyph.uv_max))
        .collect();
    let world_text = world
        .resource::<acacia_render::WorldTextDrawList>()
        .instances
        .iter()
        .map(|instance| texels(&atlas, instance.uv_min, instance.uv_max))
        .collect();
    [document, draw_list, world_text]
}

/// One frame's text work in the order the schedule runs it.
fn run_frame(world: &mut World) {
    ui_text_shaping_system(world);
    acacia_render::world_text_prepare_system(world);
    ui_paint_system(world);
}

#[test]
fn ui_and_world_text_sharing_a_full_atlas_paint_the_same_glyphs_before_and_after_it_empties() {
    let (mut world, entity) = input_canvas(SHARED_ATLAS_DOC, 400, 200);
    world.register_component::<acacia_render::TextRenderer>("TextRenderer");
    let sign = world.spawn();
    world.add_component(sign, acacia_render::TextRenderer::default().with_text("Early"));
    let label = scaled_text_node(&world, entity);
    let small = node_index(&world, entity, "#small");
    let small_text = vec![item(UIDrawKind::Text, [0.0; 4], WHITE, "Hi")];
    assert_eq!(replace(&mut world, entity, "small", small_text), Ok(true));
    // One large glyph grows the atlas to its largest size first, so nothing
    // after it moves for want of room.
    assert_eq!(replace(&mut world, entity, "large", large_text("A")), Ok(true));
    run_frame(&mut world);
    run_frame(&mut world);
    let before = painted_texels(&world, entity, label, small);
    for (consumer, bitmaps) in ["document", "draw list", "world text"].iter().zip(&before) {
        assert!(!bitmaps.is_empty(), "the {consumer} paints glyphs");
        assert!(
            bitmaps.iter().all(|bitmap| bitmap.iter().any(|&texel| texel > 0)),
            "every {consumer} glyph samples inked texels"
        );
    }
    let revision = world.resource::<GlyphAtlas>().placement_revision();

    assert_eq!(replace(&mut world, entity, "large", large_text("ABCDE")), Ok(true));
    run_frame(&mut world);
    assert_eq!(
        painted_texels(&world, entity, label, small),
        before,
        "the frame the atlas fills moves no glyph placed before"
    );
    assert_eq!(world.resource::<GlyphAtlas>().placement_revision(), revision);

    acacia_text::glyph_atlas_frame_end_system(&mut world);
    assert_eq!(
        world.resource::<GlyphAtlas>().glyph_count(),
        0,
        "the full atlas empties"
    );
    run_frame(&mut world);
    assert_eq!(
        painted_texels(&world, entity, label, small),
        before,
        "the frame after the atlas empties places every consumer's glyphs again"
    );

    acacia_text::glyph_atlas_frame_end_system(&mut world);
    let refilled = world.resource::<GlyphAtlas>().placement_revision();
    for _ in 0..2 {
        run_frame(&mut world);
        acacia_text::glyph_atlas_frame_end_system(&mut world);
        assert_eq!(
            world.resource::<GlyphAtlas>().placement_revision(),
            refilled,
            "text that alone fills the atlas keeps its glyphs"
        );
        assert_eq!(painted_texels(&world, entity, label, small), before);
    }
}
