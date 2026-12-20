//! Painting what a script drew into a `<canvas>` element.
//!
//! Shapes go through the vector path's own fill and stroke, so a rectangle or
//! path a script draws is antialiased exactly as an authored `<path>` is.
//! Text is set in the element's font at each item's size and placed in the
//! glyph atlas before paint, the way a world-space label is, because a draw
//! list is written by a script rather than laid out by the document.

use std::borrow::Cow;

use acacia_core::Rect;
use acacia_ui_api::UIDrawKind;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UITextInstance;
use acacia_ui_style::ComputedStyle;
use acacia_ui_style::units::FontMetrics;
use acacia_ui_text::{FontSystem, GlyphAtlas, PreparedText, ShapedText, TextAttributes, TextShaper};

use super::path::{fill_path, stroke_path};
use super::{MountedDom, NodeGeometry, UIDocumentStore, srgb_rgba};
use acacia_ui_mount::presentation::{DrawShapes, UIDrawItem};
use acacia_ui_mount::systems::text::{populate_glyph_atlas, refresh_glyph_uvs, use_sdf_text};

/// Set the text of every draw list that is not yet set for the scale, the faces
/// and the font it will be drawn with, place its glyphs, and then point every list's
/// glyphs at where the atlas holds them now.
///
/// Placing glyphs can grow the atlas and move glyphs placed before, so the
/// placement is read back only once every list has placed its own; a list whose
/// glyphs moved is painted again.
pub(super) fn shape_draw_lists(store: &mut UIDocumentStore, fonts: &mut FontSystem, atlas: &mut GlyphAtlas) {
    let faces = fonts.face_count();
    for (_, state) in store.iter_mut() {
        let scale = state.atlas_scale;
        let device_ratio = state.device_ratio();
        let render_mode = state.render_mode;
        state.for_each_live_node_mut(|mut live| {
            let next_shapes = {
                let Some(list) = live.state().draw_list.as_deref() else {
                    return;
                };
                let style = live.style();
                let use_sdf = use_sdf_text(render_mode, style.text_rendering);
                let font = (style.font_family.as_str(), style.font_weight, style.line_height);
                if list.shapes.as_ref().is_some_and(|shapes| {
                    shapes.scale == scale
                        && shapes.device_ratio == device_ratio
                        && shapes.faces == faces
                        && (shapes.font.0.as_str(), shapes.font.1, shapes.font.2) == font
                        && shapes.text.iter().flatten().all(|shaped| shaped.sdf == use_sdf)
                }) {
                    return;
                }
                let text: Vec<Option<ShapedText>> = list
                    .items
                    .iter()
                    .map(|item| {
                        (item.kind == UIDrawKind::Text).then(|| {
                            let mut shaped = shape(fonts, style, item, device_ratio);
                            shaped.sdf = use_sdf;
                            shaped
                        })
                    })
                    .collect();
                for shaped in text.iter().flatten() {
                    populate_glyph_atlas(shaped, fonts, atlas, scale);
                }
                DrawShapes {
                    text,
                    scale,
                    device_ratio,
                    faces,
                    font: (font.0.to_owned(), font.1, font.2),
                    revision: None,
                }
            };
            if let Some(list) = live.draw_list_mut() {
                list.shapes = Some(next_shapes);
            }
        });
    }
    let revision = Some(atlas.placement_revision());
    for (_, state) in store.iter_mut() {
        let mut refreshed = Vec::new();
        state.for_each_live_node_mut(|mut live| {
            let needs_refresh = live
                .state()
                .draw_list
                .as_deref()
                .and_then(|list| list.shapes.as_ref())
                .is_some_and(|shapes| shapes.revision != revision);
            if !needs_refresh {
                return;
            }
            if let Some(shapes) = live.draw_list_mut().and_then(|list| list.shapes.as_mut()) {
                for shaped in shapes.text.iter_mut().flatten() {
                    refresh_glyph_uvs(shaped, atlas, shapes.scale);
                }
                shapes.revision = revision;
            }
            live.mark_dirty(DirtyFlags::PAINT_DIRTY);
            refreshed.push(live.index());
        });
        for index in refreshed {
            state.geometry_cache.remove(index);
        }
    }
}

/// One text item set in the element's font at the item's size, wrapping at the
/// item's width when it has one.
fn shape(fonts: &mut FontSystem, style: &ComputedStyle, item: &UIDrawItem, device_ratio: f32) -> ShapedText {
    let size = item.font_size;
    let metrics = fonts
        .metrics_source()
        .unit_metrics(&style.font_family, style.font_weight, style.font_style);
    let mut shaper = TextShaper::new(
        fonts,
        size,
        style.line_height.resolve_on_device_pixels(size, metrics, device_ratio),
    );
    let attributes = TextAttributes {
        family: (style.font_family != "sans-serif").then_some(style.font_family.as_str()),
        weight: Some(style.font_weight),
        ..Default::default()
    };
    let width = if item.bounds[2] > 0.0 {
        item.bounds[2]
    } else {
        f32::INFINITY
    };
    shaper.shape(fonts, &PreparedText::verbatim(&item.data), attributes, width)
}

/// Emit the draw list of the `<canvas>` element at `idx`, if it holds one,
/// from the top left of its border box at `layout`.
pub(super) fn append_draw_list(
    geometry: &mut NodeGeometry,
    view: MountedDom<'_>,
    idx: u32,
    layout: &Rect,
    opacity: f32,
) {
    let Some(live) = view.live_node(idx) else {
        return;
    };
    let Some(list) = live.state().draw_list.as_deref() else {
        return;
    };
    for (at, item) in list.items.iter().enumerate() {
        let origin = [layout.x + item.bounds[0], layout.y + item.bounds[1]];
        let fill = srgb_rgba(item.fill, opacity);
        if item.kind == UIDrawKind::Text {
            let shaped = list
                .shapes
                .as_ref()
                .and_then(|shapes| shapes.text.get(at))
                .and_then(Option::as_ref);
            if let Some(shaped) = shaped {
                append_text(geometry, shaped, origin, fill);
            }
            continue;
        }
        let data = match item.kind {
            UIDrawKind::Rect => Cow::Owned(format!(
                "M 0 0 H {width} V {height} H 0 Z",
                width = item.bounds[2],
                height = item.bounds[3]
            )),
            _ => Cow::Borrowed(item.data.as_str()),
        };
        let stroke = srgb_rgba(item.stroke, opacity);
        let painted = fill_path(&data, item.fill_rule, origin, fill).and_then(|mut vertices| {
            vertices.extend(stroke_path(&data, item.stroke_width, origin, stroke)?);
            Ok(vertices)
        });
        match painted {
            Ok(vertices) => geometry.path_vertices.extend(vertices),
            Err(error) => tracing::warn!(node = idx, item = at, %error, "invalid draw list shape"),
        }
    }
}

/// The glyphs of one shaped text item, its first line's top at `origin`.
fn append_text(geometry: &mut NodeGeometry, shaped: &ShapedText, origin: [f32; 2], color: [f32; 4]) {
    for line in &shaped.lines {
        for glyph in &line.glyphs {
            if glyph.width <= 0.0 || glyph.height <= 0.0 {
                continue;
            }
            let index = geometry.text.len();
            geometry.text_baselines.insert(index, origin[1] + line.y);
            if glyph.sdf_px_range > 0.0 {
                geometry.text_sdf_ranges.insert(index, glyph.sdf_px_range);
            }
            geometry.text.push(UITextInstance {
                position: [
                    origin[0] + glyph.x + glyph.raster_offset[0],
                    origin[1] + glyph.y + glyph.raster_offset[1],
                ],
                size: [glyph.width, glyph.height],
                uv_min: glyph.uv_min,
                uv_max: glyph.uv_max,
                color,
            });
        }
    }
}
