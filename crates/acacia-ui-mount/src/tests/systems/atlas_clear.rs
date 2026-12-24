use acacia_text::GlyphAtlas;

use super::{SCALED_TEXT_DOC, atlas_region, input_canvas, scaled_text_node, shaped_glyphs, ui_text_shaping_system};
use crate::test_support::systems::fill_glyph_atlas;

/// Text that stays on screen asks the atlas for nothing once it is placed, so
/// when the atlas empties the document has to place it again on its own.
#[test]
fn placed_text_is_placed_again_in_the_frame_after_its_atlas_empties() {
    let (mut world, entity) = input_canvas(SCALED_TEXT_DOC, 400, 200);
    let text = scaled_text_node(&world, entity);
    let painted: Vec<usize> = shaped_glyphs(&world, entity, text)
        .iter()
        .enumerate()
        .filter(|(_, glyph)| glyph.width > 0.0 && glyph.height > 0.0)
        .map(|(index, _)| index)
        .collect();
    assert!(!painted.is_empty(), "the label paints glyphs");

    fill_glyph_atlas(&mut world);
    acacia_text::glyph_atlas_frame_end_system(&mut world);
    assert_eq!(
        world.resource::<GlyphAtlas>().glyph_count(),
        0,
        "the full atlas empties at the frame end"
    );

    ui_text_shaping_system(&mut world);

    let glyphs = shaped_glyphs(&world, entity, text);
    let atlas = world.resource::<GlyphAtlas>();
    let (width, height) = (atlas.width() as f32, atlas.height() as f32);
    for index in painted {
        let glyph = &glyphs[index];
        let region = atlas_region(&world, glyph, 1.0).expect("the glyph is placed again");
        assert_eq!(
            (glyph.uv_min, glyph.uv_max),
            (
                [region.x as f32 / width, region.y as f32 / height],
                [
                    (region.x as f32 + region.width as f32) / width,
                    (region.y as f32 + region.height as f32) / height
                ]
            ),
            "glyph {index} samples its new region"
        );
    }
}
