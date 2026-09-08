use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_ui_paint::{UiCanvasDrawEntry, UiTextInstance, UiWorldSpaceDrawList};
use acacia_ui_text::{Font, FontSystem, GlyphAtlas, PreparedText, TextAttributes, TextShaper};

use super::builder::DrawListBuilder;
use crate::TextRenderer;

pub(super) fn append_world_text(
    world: &World,
    builder: &mut DrawListBuilder,
    list: &mut UiWorldSpaceDrawList,
    next_view: &mut u32,
) {
    let resources = world.resources();
    let Some(mut fonts) = resources.borrow_mut::<FontSystem>() else {
        return;
    };
    let Some(mut atlas) = resources.borrow_mut::<GlyphAtlas>() else {
        return;
    };
    let server = resources.borrow::<AssetServer>();
    world.query_each::<(Entity, &TextRenderer), acacia_ecs::Active>(|(entity, renderer)| {
        if !renderer.visible || renderer.text.is_empty() || renderer.validate().is_err() {
            return;
        }
        let family = if renderer.font == AssetId::NIL {
            None
        } else {
            let Some(asset) = server
                .as_ref()
                .and_then(|server| server.load::<Font>(renderer.font).get())
            else {
                return;
            };
            Some(asset.family.clone())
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
            TextAttributes {
                family: family.as_deref(),
                ..Default::default()
            },
            width,
        );
        let layout_size = [shaped.width.max(1.0), shaped.height.max(1.0)];
        let mut entry = UiCanvasDrawEntry {
            entity,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_order: renderer.sorting_order,
            target_camera: None,
            world_placement: Some(entity),
            view_index: *next_view,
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
            batch_start: builder.batch_len(),
            batch_count: 0,
        };
        let scale = acacia_ui_paint::world_ui_raster_scale(world, &entry).unwrap_or(1.0);
        super::super::text::populate_glyph_uvs(&mut shaped, &mut fonts, &mut atlas, scale);
        builder.begin_canvas(entity);
        builder.clip_to_root();
        for line in &shaped.lines {
            for glyph in &line.glyphs {
                if glyph.width <= 0.0 || glyph.height <= 0.0 {
                    continue;
                }
                builder.push_text(UiTextInstance {
                    position: [
                        glyph.x + glyph.raster_offset[0],
                        glyph.y + glyph.raster_offset[1],
                    ],
                    size: [glyph.width, glyph.height],
                    uv_min: glyph.uv_min,
                    uv_max: glyph.uv_max,
                    color: acacia_ui_paint::srgb_to_linear(renderer.color),
                });
            }
        }
        builder.flush();
        entry.batch_count = builder.batch_len() - entry.batch_start;
        if entry.batch_count > 0 {
            *next_view = next_view.saturating_add(1);
            list.entries.push(entry);
        }
    });
}
