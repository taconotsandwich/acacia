//! Painting what a script drew into a `<ui-draw>` element.
//!
//! Shapes go through the vector path's own fill and stroke, so a rectangle or
//! path a script draws is antialiased exactly as an authored `vector-path` is.
//! Text is set in the element's font at each item's size and placed in the
//! glyph atlas before paint, the way a world-space label is, because a draw
//! list is written by a script rather than laid out by the document.

use std::borrow::Cow;

use acacia_core::Rect;
use acacia_ui_api::{UiDrawKind, UiFillRule};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UiTextInstance;
use acacia_ui_style::{Color, ComputedStyle, FillRule};
use acacia_ui_text::{FontSystem, GlyphAtlas, PreparedText, ShapedText, TextAttributes, TextShaper};

use super::path::{fill_path, stroke_path};
use super::{MountedDom, NodeGeometry, UiDocumentStore, linear_rgba};
use acacia_ui_mount::presentation::{DrawShapes, UiDrawItem};
use acacia_ui_mount::systems::text::{populate_glyph_atlas, refresh_glyph_uvs, use_sdf_text};

/// Set the text of every draw list that is not yet set for the scale, the faces
/// and the font it will be drawn with, place its glyphs, and then point every list's
/// glyphs at where the atlas holds them now.
///
/// Placing glyphs can grow the atlas and move glyphs placed before, so the
/// placement is read back only once every list has placed its own; a list whose
/// glyphs moved is painted again.
pub(super) fn shape_draw_lists(store: &mut UiDocumentStore, fonts: &mut FontSystem, atlas: &mut GlyphAtlas) {
    let faces = fonts.face_count();
    for (_, state) in store.iter_mut() {
        let scale = state.atlas_scale;
        let render_mode = state.render_mode;
        for node in &mut state.nodes {
            let Some(list) = node.draw_list.as_deref_mut() else {
                continue;
            };
            let style = &node.computed_style;
            let use_sdf = use_sdf_text(render_mode, style.text_rendering);
            let font = (style.font_family.as_str(), style.font_weight, style.line_height);
            if list.shapes.as_ref().is_some_and(|shapes| {
                shapes.scale == scale
                    && shapes.faces == faces
                    && (shapes.font.0.as_str(), shapes.font.1, shapes.font.2) == font
                    && shapes.text.iter().flatten().all(|shaped| shaped.sdf == use_sdf)
            }) {
                continue;
            }
            let text: Vec<Option<ShapedText>> = list
                .items
                .iter()
                .map(|item| {
                    (item.kind == UiDrawKind::Text).then(|| {
                        let mut shaped = shape(fonts, style, item);
                        shaped.sdf = use_sdf;
                        shaped
                    })
                })
                .collect();
            for shaped in text.iter().flatten() {
                populate_glyph_atlas(shaped, fonts, atlas, scale);
            }
            list.shapes = Some(DrawShapes {
                text,
                scale,
                faces,
                font: (font.0.to_owned(), font.1, font.2),
                revision: None,
            });
        }
    }
    let revision = Some(atlas.placement_revision());
    for (_, state) in store.iter_mut() {
        for index in 0..state.nodes.len() {
            let Some(shapes) = state.nodes[index]
                .draw_list
                .as_deref_mut()
                .and_then(|list| list.shapes.as_mut())
            else {
                continue;
            };
            if shapes.revision == revision {
                continue;
            }
            for shaped in shapes.text.iter_mut().flatten() {
                refresh_glyph_uvs(shaped, atlas, shapes.scale);
            }
            shapes.revision = revision;
            state.nodes[index].mark(DirtyFlags::PAINT_DIRTY);
            state.geometry_cache.remove(index as u32);
        }
    }
}

/// One text item set in the element's font at the item's size, wrapping at the
/// item's width when it has one.
fn shape(fonts: &mut FontSystem, style: &ComputedStyle, item: &UiDrawItem) -> ShapedText {
    let size = item.font_size;
    let mut shaper = TextShaper::new(fonts, size, style.line_height.resolve(size));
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

/// Emit the draw list of the `<ui-draw>` element at `idx`, if it holds one,
/// from the top left of its border box at `layout`.
pub(super) fn append_draw_list(
    geometry: &mut NodeGeometry,
    view: MountedDom<'_>,
    idx: u32,
    layout: &Rect,
    opacity: f32,
) {
    let Some(list) = view.nodes[idx as usize].draw_list.as_deref() else {
        return;
    };
    for (at, item) in list.items.iter().enumerate() {
        let origin = [layout.x + item.bounds[0], layout.y + item.bounds[1]];
        let fill = linear_rgba(color(item.fill), opacity);
        if item.kind == UiDrawKind::Text {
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
            UiDrawKind::Rect => Cow::Owned(format!(
                "M 0 0 H {width} V {height} H 0 Z",
                width = item.bounds[2],
                height = item.bounds[3]
            )),
            _ => Cow::Borrowed(item.data.as_str()),
        };
        let stroke = linear_rgba(color(item.stroke), opacity);
        let rule = match item.fill_rule {
            UiFillRule::NonZero => FillRule::NonZero,
            UiFillRule::EvenOdd => FillRule::EvenOdd,
        };
        let painted = fill_path(&data, rule, origin, fill).and_then(|mut vertices| {
            vertices.extend(stroke_path(&data, item.stroke_width, origin, stroke)?);
            Ok(vertices)
        });
        match painted {
            Ok(vertices) => geometry.path_vertices.extend(vertices),
            Err(error) => tracing::warn!(node = idx, item = at, %error, "invalid draw list shape"),
        }
    }
}

/// A draw item's straight-alpha sRGB colour as a style colour.
fn color([r, g, b, a]: [f32; 4]) -> Color {
    Color { r, g, b, a }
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
            geometry.text.push(UiTextInstance {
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
