use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_ui_paint::{UiCanvasDrawEntry, UiTextInstance, UiWorldSpaceDrawList};
use acacia_ui_text::{Font, FontSystem, GlyphAtlas, PreparedText, ShapedText, TextShaper};

use super::builder::DrawListBuilder;
use acacia_ui_mount::text_renderer::TextRenderer;

pub(super) struct PreparedWorldText {
    entry: UiCanvasDrawEntry,
    shaped: ShapedText,
    scale: f32,
    color: [f32; 4],
}

pub(super) fn prepare_world_text(world: &World) -> Vec<PreparedWorldText> {
    let mut prepared = Vec::new();
    let resources = world.resources();
    let Some(mut fonts) = resources.borrow_mut::<FontSystem>() else {
        return prepared;
    };
    let Some(mut atlas) = resources.borrow_mut::<GlyphAtlas>() else {
        return prepared;
    };
    let server = resources.borrow::<AssetServer>();
    world.query_each::<(Entity, &TextRenderer), acacia_ecs::Active, ()>(|(entity, renderer)| {
        if !renderer.visible || renderer.text.is_empty() || renderer.validate().is_err() {
            return;
        }
        let font = if renderer.font == AssetId::NIL {
            None
        } else {
            let Some(asset) = server
                .as_ref()
                .and_then(|server| server.load::<Font>(renderer.font).get())
            else {
                return;
            };
            Some(asset)
        };
        let mut shaper = TextShaper::new(&mut fonts, renderer.font_size, renderer.font_size * 1.2);
        let width = if renderer.max_width == 0.0 {
            f32::INFINITY
        } else {
            renderer.max_width * renderer.pixels_per_unit
        };
        let mut shaped = shaper.shape(
            &mut fonts,
            &PreparedText::verbatim(&renderer.text),
            font.as_ref().map(|font| font.text_attributes()).unwrap_or_default(),
            width,
        );
        shaped.sdf = true;
        let layout_size = [shaped.width.max(1.0), shaped.height.max(1.0)];
        let entry = UiCanvasDrawEntry {
            entity,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_layer: renderer.sort_layer,
            sort_order: renderer.sort_order,
            target_camera: None,
            world_placement: Some(entity),
            view_index: 0,
            view_count: 1,
            layout_size,
            screen_rect: None,
            pixels_per_unit: renderer.pixels_per_unit,
            world_size: [
                layout_size[0] / renderer.pixels_per_unit,
                layout_size[1] / renderer.pixels_per_unit,
            ],
            depth_test: false,
            face_camera: false,
            batch_start: 0,
            batch_count: 0,
        };
        let scale = acacia_ui_paint::world_ui_raster_scale(world, &entry).unwrap_or(1.0);
        acacia_ui_mount::systems::text::populate_glyph_atlas(&shaped, &mut fonts, &mut atlas, scale);
        prepared.push(PreparedWorldText {
            entry,
            shaped,
            scale,
            color: acacia_ui_paint::srgb_to_linear([
                renderer.color.r,
                renderer.color.g,
                renderer.color.b,
                renderer.color.a,
            ]),
        });
    });
    // A later world label may grow the atlas and move an earlier label's
    // glyphs. Resolve every UV only after all insertions have completed.
    for text in &mut prepared {
        acacia_ui_mount::systems::text::refresh_glyph_uvs(&mut text.shaped, &atlas, text.scale);
    }
    prepared
}

pub(super) fn append_world_text(
    prepared: Vec<PreparedWorldText>,
    builder: &mut DrawListBuilder,
    list: &mut UiWorldSpaceDrawList,
    next_view: &mut u32,
) {
    for text in prepared {
        let mut entry = text.entry;
        entry.view_index = *next_view;
        entry.batch_start = builder.batch_len();
        builder.begin_canvas(entry.id());
        builder.clip_to_root();
        for line in &text.shaped.lines {
            for glyph in &line.glyphs {
                if glyph.width <= 0.0 || glyph.height <= 0.0 {
                    continue;
                }
                builder.push_line_text_with_sdf(
                    UiTextInstance {
                        position: [glyph.x + glyph.raster_offset[0], glyph.y + glyph.raster_offset[1]],
                        size: [glyph.width, glyph.height],
                        uv_min: glyph.uv_min,
                        uv_max: glyph.uv_max,
                        color: text.color,
                    },
                    Some(line.y),
                    glyph.sdf_px_range,
                );
            }
        }
        builder.flush();
        entry.batch_count = builder.batch_len() - entry.batch_start;
        if entry.batch_count > 0 {
            *next_view = next_view.saturating_add(1);
            list.entries.push(entry);
        }
    }
}
