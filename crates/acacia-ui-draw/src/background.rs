//! What paints behind an element's own content: its background image layer,
//! and the longhands that place it.
//!
//! CSS gives that layer two unrelated payloads. One is pixels somebody else
//! produced, sized and tiled by `background-size`, `-position` and `-repeat`
//! against a natural size only the loaded image knows; the other is a gradient
//! the engine draws itself, which has no natural size and so nothing for those
//! longhands to place. They meet here because the cascade lets either replace
//! the other, and part company immediately after.

use super::*;

use acacia_ui_api::{UIBackgroundRepeatStyle, UIRadialGradientShape};
use acacia_ui_paint::{NormalizedGradient, UIGradientQuad};
use acacia_ui_style::{BackgroundPosition, Gradient, GradientGeometry, LinearDirection};

const MAX_GRADIENT_TILES_PER_AXIS: i32 = 256;

fn layer_at<T: Copy>(values: &[T], layer: usize, default: T) -> T {
    if values.is_empty() {
        default
    } else {
        values[layer % values.len()]
    }
}

/// Emit all background image/gradient layers into `geo` in back-to-front paint
/// order (from the last specified layer up to index 0).
///
/// Each layer resolves its own positioning box (`background-origin`), size,
/// position, repeat, and clipping box (`background-clip`) with wrap-around
/// indexing per CSS Backgrounds Level 3.
pub(super) fn emit_background_layers(
    geo: &mut NodeGeometry,
    style: &ComputedStyle,
    layout: &acacia_core::Rect,
    cb_width: f32,
    opacity: f32,
    sampler: UIImageSampler,
) {
    let layer_count = style.background_image.len();
    for layer in (0..layer_count).rev() {
        let image = &style.background_image[layer];
        match image {
            BackgroundImage::None => continue,
            BackgroundImage::Url(key) if key.is_empty() => continue,
            _ => {}
        }
        let clip_kind = layer_at(&style.background_clip, layer, BackgroundBox::BorderBox);
        let origin_kind = layer_at(&style.background_origin, layer, BackgroundBox::PaddingBox);
        let clip = paint_box(style, clip_kind, layout, cb_width);
        if clip.rect.width() <= 0.0 || clip.rect.height() <= 0.0 {
            continue;
        }
        let origin = paint_box(style, origin_kind, layout, cb_width);
        if origin.rect.width() <= 0.0 || origin.rect.height() <= 0.0 {
            continue;
        }
        match image {
            BackgroundImage::None => {}
            BackgroundImage::Url(key) => {
                geo.background_layers.push(BackgroundLayerGeometry {
                    clip: clip_kind,
                    kind: BackgroundLayerKind::Image(UIImageInstance {
                        source: UIImageSource::Key(key.clone()),
                        instance: image_quad(&origin.rect, opacity),
                        placement: UIImagePlacement::Background(ui_background_image_layout_at(style, layer)),
                        sampler,
                    }),
                });
            }
            BackgroundImage::Gradient(gradient) => {
                let size = layer_at(&style.background_size, layer, BackgroundSize::default());
                let position = layer_at(&style.background_position, layer, BackgroundPosition::default());
                let repeat = layer_at(&style.background_repeat, layer, BackgroundRepeat::default());
                emit_gradient_layer(
                    geo, gradient, &origin, &clip, clip_kind, size, position, repeat, opacity,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_gradient_layer(
    geo: &mut NodeGeometry,
    gradient: &Gradient,
    origin: &PaintedBox,
    clip: &PaintedBox,
    clip_kind: BackgroundBox,
    size: BackgroundSize,
    position: BackgroundPosition,
    repeat: BackgroundRepeat,
    opacity: f32,
) {
    let explicit_size = match size {
        BackgroundSize::Explicit { width, height }
            if width != BackgroundSizeValue::Auto || height != BackgroundSizeValue::Auto =>
        {
            Some((width, height))
        }
        _ => None,
    };
    let Some((size_w, size_h)) = explicit_size else {
        if let Some(quad) = gradient_quad_with_origin(gradient, origin, clip, opacity) {
            geo.background_layers.push(BackgroundLayerGeometry {
                clip: clip_kind,
                kind: BackgroundLayerKind::Gradient(quad),
            });
        }
        return;
    };

    let tile_w = match size_w {
        BackgroundSizeValue::Auto => origin.rect.width(),
        BackgroundSizeValue::Length(lp) => resolve_lp(&lp, origin.rect.width()).max(0.0),
    };
    let tile_h = match size_h {
        BackgroundSizeValue::Auto => origin.rect.height(),
        BackgroundSizeValue::Length(lp) => resolve_lp(&lp, origin.rect.height()).max(0.0),
    };
    if tile_w <= 0.0 || tile_h <= 0.0 {
        return;
    }

    let (tile_w, step_x) = gradient_repeat_axis(origin.rect.width(), tile_w, repeat.x);
    let (tile_h, step_y) = gradient_repeat_axis(origin.rect.height(), tile_h, repeat.y);
    let offset_x = resolve_bg_position_axis(position.x, origin.rect.width() - tile_w, origin.rect.width());
    let offset_y = resolve_bg_position_axis(position.y, origin.rect.height() - tile_h, origin.rect.height());
    let base_x = origin.rect.x() + offset_x;
    let base_y = origin.rect.y() + offset_y;

    let (kx_start, kx_end) = tile_range(base_x, tile_w, step_x, clip.rect.x(), clip.rect.width(), repeat.x);
    let (ky_start, ky_end) = tile_range(base_y, tile_h, step_y, clip.rect.y(), clip.rect.height(), repeat.y);

    for ky in ky_start..=ky_end {
        let y = base_y + (ky as f32) * step_y;
        for kx in kx_start..=kx_end {
            let x = base_x + (kx as f32) * step_x;
            let tile_box = PaintedBox {
                rect: acacia_core::engine::rect(x, y, tile_w, tile_h),
                corner_radii: [0.0; 4],
                elliptical_radii: [[0.0; 2]; 4],
            };
            if let Some(quad) = gradient_quad(gradient, &tile_box, opacity) {
                geo.background_layers.push(BackgroundLayerGeometry {
                    clip: clip_kind,
                    kind: BackgroundLayerKind::Gradient(quad),
                });
            }
        }
    }
}

fn gradient_repeat_axis(area: f32, tile: f32, repeat: UIBackgroundRepeatStyle) -> (f32, f32) {
    match repeat {
        UIBackgroundRepeatStyle::Round if tile > 0.0 => {
            let count = (area / tile).round().max(1.0);
            let adjusted = area / count;
            (adjusted, adjusted)
        }
        UIBackgroundRepeatStyle::Space if tile > 0.0 && tile < area => {
            let count = (area / tile).floor();
            if count >= 2.0 {
                let gap = (area - count * tile) / (count - 1.0);
                (tile, tile + gap)
            } else {
                (tile, tile)
            }
        }
        _ => (tile, tile),
    }
}

fn tile_range(
    base: f32,
    tile: f32,
    step: f32,
    clip_start: f32,
    clip_len: f32,
    repeat: UIBackgroundRepeatStyle,
) -> (i32, i32) {
    if repeat == UIBackgroundRepeatStyle::NoRepeat || step < 1.0 || tile <= 0.0 || clip_len <= 0.0 {
        return (0, 0);
    }
    const EPS: f32 = 1e-3;
    let min_k = ((clip_start + EPS - (base + tile)) / step).ceil() as i32;
    let max_k = ((clip_start + clip_len - EPS - base) / step).floor() as i32;
    if max_k < min_k {
        return (1, 0);
    }
    let clamped_max = max_k.min(min_k + MAX_GRADIENT_TILES_PER_AXIS - 1);
    (min_k, clamped_max)
}

fn resolve_bg_position_axis(axis: BackgroundPositionAxis, free_space: f32, area: f32) -> f32 {
    match axis {
        BackgroundPositionAxis::Offset(lp) => resolve_lp(&lp, free_space),
        BackgroundPositionAxis::Start(lp) => resolve_lp(&lp, area),
        BackgroundPositionAxis::End(lp) => free_space - resolve_lp(&lp, area),
    }
}

/// Compute a gradient quad across `origin` and project onto `clip` when
/// `origin` sits inside `clip`, otherwise emitting at `origin` for clip-tree
/// clipping on replay.
fn gradient_quad_with_origin(
    gradient: &Gradient,
    origin: &PaintedBox,
    clip: &PaintedBox,
    opacity: f32,
) -> Option<UIGradientQuad> {
    if boxes_equal(&origin.rect, &clip.rect) {
        return gradient_quad(gradient, clip, opacity);
    }
    if rect_contains(&clip.rect, &origin.rect)
        && let Some(projected) = project_gradient_to_clip(gradient, origin, clip, opacity)
    {
        return Some(projected);
    }
    gradient_quad(gradient, origin, opacity)
}

fn boxes_equal(a: &acacia_core::Rect, b: &acacia_core::Rect) -> bool {
    (a.x() - b.x()).abs() <= 1e-3
        && (a.y() - b.y()).abs() <= 1e-3
        && (a.width() - b.width()).abs() <= 1e-3
        && (a.height() - b.height()).abs() <= 1e-3
}

fn rect_contains(outer: &acacia_core::Rect, inner: &acacia_core::Rect) -> bool {
    const EPS: f32 = 1e-3;
    inner.x() >= outer.x() - EPS
        && inner.y() >= outer.y() - EPS
        && inner.x() + inner.width() <= outer.x() + outer.width() + EPS
        && inner.y() + inner.height() <= outer.y() + outer.height() + EPS
}

fn project_gradient_to_clip(
    gradient: &Gradient,
    origin: &PaintedBox,
    clip: &PaintedBox,
    opacity: f32,
) -> Option<UIGradientQuad> {
    let orig_size = [origin.rect.width(), origin.rect.height()];
    let clip_size = [clip.rect.width(), clip.rect.height()];
    if orig_size[0] <= 0.0 || orig_size[1] <= 0.0 || clip_size[0] <= 0.0 || clip_size[1] <= 0.0 {
        return None;
    }
    let orig_geom = paint_geometry(gradient.geometry, orig_size);
    let orig_stops = paint_stops(gradient, orig_geom, orig_size);
    let base = NormalizedGradient::normalize(orig_geom, &orig_stops)?;

    let (clip_geom, mapped_stops): (acacia_ui_paint::GradientGeometry, Vec<acacia_ui_paint::GradientStop>) =
        match orig_geom {
            acacia_ui_paint::GradientGeometry::Linear { angle } => {
                let line_orig = orig_geom.line(orig_size);
                let line_clip = acacia_ui_paint::GradientGeometry::Linear { angle }.line(clip_size);
                let denom = line_clip.extent[0] * line_clip.extent[0] + line_clip.extent[1] * line_clip.extent[1];
                if denom <= 1e-6 {
                    return None;
                }
                let orig0 = [
                    origin.rect.x() + line_orig.origin[0],
                    origin.rect.y() + line_orig.origin[1],
                ];
                let clip0 = [clip.rect.x() + line_clip.origin[0], clip.rect.y() + line_clip.origin[1]];
                let stops = base
                    .stops()
                    .iter()
                    .map(|stop| {
                        let px = orig0[0] + stop.position * line_orig.extent[0] - clip0[0];
                        let py = orig0[1] + stop.position * line_orig.extent[1] - clip0[1];
                        let pos = (px * line_clip.extent[0] + py * line_clip.extent[1]) / denom;
                        acacia_ui_paint::GradientStop {
                            color: stop.color,
                            position: Some(pos),
                        }
                    })
                    .collect();
                (acacia_ui_paint::GradientGeometry::Linear { angle }, stops)
            }
            acacia_ui_paint::GradientGeometry::Conic { from, center } => {
                let cx = origin.rect.x() + center[0] * orig_size[0];
                let cy = origin.rect.y() + center[1] * orig_size[1];
                let new_center = [(cx - clip.rect.x()) / clip_size[0], (cy - clip.rect.y()) / clip_size[1]];
                let stops = base
                    .stops()
                    .iter()
                    .map(|stop| acacia_ui_paint::GradientStop {
                        color: stop.color,
                        position: Some(stop.position),
                    })
                    .collect();
                (
                    acacia_ui_paint::GradientGeometry::Conic {
                        from,
                        center: new_center,
                    },
                    stops,
                )
            }
            acacia_ui_paint::GradientGeometry::Radial {
                shape: UIRadialGradientShape::Circle,
                center,
            } => {
                let cx = origin.rect.x() + center[0] * orig_size[0];
                let cy = origin.rect.y() + center[1] * orig_size[1];
                let new_center = [(cx - clip.rect.x()) / clip_size[0], (cy - clip.rect.y()) / clip_size[1]];
                let clip_geom = acacia_ui_paint::GradientGeometry::Radial {
                    shape: UIRadialGradientShape::Circle,
                    center: new_center,
                };
                let line_orig = orig_geom.line(orig_size);
                let line_clip = clip_geom.line(clip_size);
                if line_clip.extent[0] <= 1e-6 {
                    return None;
                }
                let ratio = line_orig.extent[0] / line_clip.extent[0];
                let stops = base
                    .stops()
                    .iter()
                    .map(|stop| acacia_ui_paint::GradientStop {
                        color: stop.color,
                        position: Some(stop.position * ratio),
                    })
                    .collect();
                (clip_geom, stops)
            }
            acacia_ui_paint::GradientGeometry::Radial {
                shape: UIRadialGradientShape::Ellipse,
                ..
            } => return None,
        };

    Some(UIGradientQuad {
        position: [clip.rect.x(), clip.rect.y()],
        size: clip_size,
        corner_radii: clip.corner_radii,
        color: [1.0, 1.0, 1.0, opacity],
        gradient: NormalizedGradient::normalize(clip_geom, &mapped_stops)?,
    })
}

/// The gradient quad `gradient` paints inside `box_`, or `None` when it cannot
/// be drawn.
///
/// Everything the author left to the box is resolved here, because this is the
/// first place the box is known: a corner becomes an angle, a position becomes
/// a fraction of the box, and a stop written in pixels becomes a fraction of a
/// colour line whose length the box decides. Nothing is resolved twice -- the
/// normalized gradient that comes out is the whole of what the ramp cache and
/// the shader are given.
pub(super) fn gradient_quad(gradient: &Gradient, box_: &PaintedBox, opacity: f32) -> Option<UIGradientQuad> {
    let size = [box_.rect.width(), box_.rect.height()];
    let geometry = paint_geometry(gradient.geometry, size);
    let stops = paint_stops(gradient, geometry, size);
    Some(UIGradientQuad {
        position: [box_.rect.x(), box_.rect.y()],
        size,
        corner_radii: box_.corner_radii,
        color: [1.0, 1.0, 1.0, opacity],
        gradient: NormalizedGradient::normalize(geometry, &stops)?,
    })
}

/// The analytic gradient mask `gradient` evaluates across `size`.
///
/// Resolved against the box exactly as a background gradient is, so a gradient
/// masks the exact shape it would paint without allocating a 2D mask texture.
pub(super) fn gradient_mask(gradient: &Gradient, size: [f32; 2]) -> Option<UIMaskSource> {
    let geometry = paint_geometry(gradient.geometry, size);
    let stops = paint_stops(gradient, geometry, size);
    let gradient = NormalizedGradient::normalize(geometry, &stops)?;
    UIGradientMask::new(gradient, size).map(UIMaskSource::Gradient)
}

/// The authored stops, each placed as a fraction of the colour line `geometry`
/// runs in a box of `size`.
fn paint_stops(
    gradient: &Gradient,
    geometry: acacia_ui_paint::GradientGeometry,
    size: [f32; 2],
) -> Vec<acacia_ui_paint::GradientStop> {
    let line_length = geometry.line_length(size);
    gradient
        .stops
        .iter()
        .map(|stop| acacia_ui_paint::GradientStop {
            color: [stop.color.r(), stop.color.g(), stop.color.b(), stop.color.a()],
            position: stop.position.map(|position| {
                if line_length > 0.0 {
                    resolve_lp(&position, line_length) / line_length
                } else {
                    0.0
                }
            }),
        })
        .collect()
}

/// The authored geometry with the box folded into it.
fn paint_geometry(geometry: GradientGeometry, size: [f32; 2]) -> acacia_ui_paint::GradientGeometry {
    match geometry {
        GradientGeometry::Linear { direction } => acacia_ui_paint::GradientGeometry::Linear {
            angle: acacia_ui_api::UIAngle::radians(linear_angle(direction, size)),
        },
        GradientGeometry::Radial { shape, center } => acacia_ui_paint::GradientGeometry::Radial {
            shape,
            center: [center_fraction(center.x, size[0]), center_fraction(center.y, size[1])],
        },
        GradientGeometry::Conic { from, center } => acacia_ui_paint::GradientGeometry::Conic {
            from: acacia_ui_api::UIAngle::radians(from.radians()),
            center: [center_fraction(center.x, size[0]), center_fraction(center.y, size[1])],
        },
    }
}

/// The angle a linear gradient's colour line runs at, in radians clockwise
/// from up.
///
/// A named corner is the one direction that cannot be an authored angle: CSS
/// puts the line perpendicular to the diagonal between the two neighbouring
/// corners, so that the corner itself and the two beside it all sit at the same
/// point on the line. That perpendicular is `atan2(width, height)` from the
/// vertical, mirrored into whichever quadrant the corner names, and it changes
/// with the box's proportions.
fn linear_angle(direction: LinearDirection, [width, height]: [f32; 2]) -> f32 {
    match direction {
        LinearDirection::Angle(angle) => angle.radians(),
        LinearDirection::Corner { right, bottom } => {
            let quadrant = width.max(0.0).atan2(height.max(0.0));
            match (right, bottom) {
                (true, false) => quadrant,
                (true, true) => std::f32::consts::PI - quadrant,
                (false, true) => std::f32::consts::PI + quadrant,
                (false, false) => -quadrant,
            }
        }
    }
}

/// Where a radial or conic gradient's centre sits on one axis, as a fraction of
/// the box.
///
/// The three ways CSS spells a position all name a point rather than a box to
/// place, which is why a percentage here is a percentage of the whole axis
/// rather than of the room a tile leaves over.
fn center_fraction(axis: BackgroundPositionAxis, extent: f32) -> f32 {
    if extent <= 0.0 {
        return 0.0;
    }
    let offset = match axis {
        BackgroundPositionAxis::Offset(length) | BackgroundPositionAxis::Start(length) => resolve_lp(&length, extent),
        BackgroundPositionAxis::End(length) => extent - resolve_lp(&length, extent),
    };
    offset / extent
}
