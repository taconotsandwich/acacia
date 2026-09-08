use super::{assert_pixel, pixel, render_configured, CanvasMode};
use acacia_gpu::TextureFormat;
use acacia_ui_paint::{BatchKind, ClipId, UiBatch, UiDrawList, UiRectInstance, UiTextInstance};
use acacia_ui_text::{FontSystem, GlyphAtlas, PreparedText, TextAttributes, TextShaper};

fn fractional_coverage_atlas() -> (GlyphAtlas, [f32; 2], f32) {
    let mut fonts = FontSystem::new();
    let shaped = TextShaper::new(&mut fonts, 20.0, 24.0).shape(
        &mut fonts,
        &PreparedText::verbatim("Handgloves"),
        TextAttributes::default(),
        400.0,
    );
    let mut atlas = GlyphAtlas::new();
    for glyph in shaped.lines.iter().flat_map(|line| &line.glyphs) {
        let (key, cache_key) = glyph.raster_keys(1.0);
        atlas.get_or_insert(&mut fonts, key, cache_key).unwrap();
    }
    let (index, &coverage) = atlas
        .data()
        .iter()
        .enumerate()
        .find(|(_, value)| (96..=160).contains(*value))
        .expect("a rasterized font must contain fractional edge coverage");
    let uv = [
        ((index as u32 % atlas.width()) as f32 + 0.5) / atlas.width() as f32,
        ((index as u32 / atlas.width()) as f32 + 0.5) / atlas.height() as f32,
    ];
    (atlas, uv, coverage as f32 / 255.0)
}

#[test]
fn glyph_coverage_blends_once_like_other_ui_primitives() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb] {
        for alpha in [1.0, 0.5] {
            let (atlas, uv, coverage) = fractional_coverage_atlas();
            let color = acacia_ui_paint::srgb_to_linear([0.5, 0.5, 0.5, alpha]);
            let mut list = UiDrawList::new();
            // A constant UV at a real raster texel isolates coverage from
            // placement and interpolation, while using the production atlas.
            list.text_instances.push(UiTextInstance {
                position: [8.0, 8.0],
                size: [16.0, 16.0],
                uv_min: uv,
                uv_max: uv,
                color,
            });
            list.rect_instances.push(UiRectInstance::solid(
                [32.0, 8.0],
                [16.0, 16.0],
                [color[0], color[1], color[2], alpha * coverage],
            ));
            for kind in [BatchKind::Text, BatchKind::Rect] {
                list.batches.push(UiBatch {
                    kind,
                    instance_start: 0,
                    instance_count: 1,
                    clip: ClipId::ROOT,
                    image_source: None,
                    image_sampler: Default::default(),
                    transform: None,
                    view_slot: 0,
                });
            }
            let pixels = render_configured(&gpu, list, format, CanvasMode::Overlay, |world| {
                world.insert_resource(atlas);
            });
            let reference = pixel(&pixels, [40, 16]);
            assert!(reference[0] > 10, "reference must paint visibly");
            eprintln!("glyph coverage {coverage}, authored alpha {alpha}, {format:?}");
            assert_pixel(&pixels, [16, 16], reference, 1);
        }
    }
}
