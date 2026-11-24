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

use acacia_ui_paint::{NormalizedGradient, UiGradientImage, UiGradientQuad};
use acacia_ui_style::{Gradient, GradientGeometry, LinearDirection, RadialGradientShape};

/// Emit the element's background image layer into `geo`.
///
/// The layer is painted at `background` -- the box `background-clip` named --
/// rather than at the border box, so the clip is geometry rather than a
/// scissor and survives the element's rounded corners.
pub(super) fn emit_background_image(
    geo: &mut NodeGeometry,
    style: &ComputedStyle,
    background: &PaintedBox,
    opacity: f32,
    sampler: UiImageSampler,
) {
    match &style.background_image {
        BackgroundImage::None => {}
        BackgroundImage::Url(key) if key.is_empty() => {}
        BackgroundImage::Url(key) => geo.images.push(UiImageInstance {
            source: UiImageSource::Asset(key.clone()),
            instance: image_quad(&background.rect, opacity),
            placement: UiImagePlacement::Background(ui_background_image_layout(style)),
            sampler,
        }),
        // A gradient has no source to size itself against, so the longhands
        // that place an image have nothing to place: it fills the clipped box,
        // and its own colour line is where it varies.
        BackgroundImage::Gradient(gradient) => {
            geo.gradients
                .extend(gradient_quad(gradient, background, opacity));
        }
    }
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
pub(super) fn gradient_quad(
    gradient: &Gradient,
    box_: &PaintedBox,
    opacity: f32,
) -> Option<UiGradientQuad> {
    let size = [box_.rect.width, box_.rect.height];
    let geometry = paint_geometry(gradient.geometry, size);
    let mut stops = paint_stops(gradient, geometry, size);
    // The ramp stores eight-bit channels. Keep a shared low opacity in the
    // floating-point draw color so faint stops retain the full alpha range
    // during ramp interpolation instead of collapsing to a few levels.
    let alpha_scale = stops
        .iter()
        .map(|stop| stop.color[3])
        .fold(0.0, f32::max)
        .min(1.0);
    if alpha_scale > 0.0 && alpha_scale < 1.0 {
        for stop in &mut stops {
            stop.color[3] /= alpha_scale;
        }
    }
    Some(UiGradientQuad {
        position: [box_.rect.x, box_.rect.y],
        size,
        corner_radii: box_.corner_radii,
        color: [1.0, 1.0, 1.0, opacity * alpha_scale],
        gradient: NormalizedGradient::normalize(geometry, &stops)?,
    })
}

/// The image `gradient` paints across a box of `size`, for something that
/// reads a gradient as pixels rather than drawing it as a quad: a mask.
///
/// It is resolved against the box exactly as a background gradient is, so a
/// gradient masks the very shape it would have painted.
pub(super) fn gradient_image(gradient: &Gradient, size: [f32; 2]) -> Option<UiImageSource> {
    let geometry = paint_geometry(gradient.geometry, size);
    let stops = paint_stops(gradient, geometry, size);
    let gradient = NormalizedGradient::normalize(geometry, &stops)?;
    UiGradientImage::new(gradient, size).map(UiImageSource::Gradient)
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
            color: linear_rgba(stop.color, 1.0),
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
            angle: acacia_ui_api::UiAngle::radians(linear_angle(direction, size)),
        },
        GradientGeometry::Radial { shape, center } => acacia_ui_paint::GradientGeometry::Radial {
            shape: match shape {
                RadialGradientShape::Circle => acacia_ui_api::UiRadialGradientShape::Circle,
                RadialGradientShape::Ellipse => acacia_ui_api::UiRadialGradientShape::Ellipse,
            },
            center: [
                center_fraction(center.x, size[0]),
                center_fraction(center.y, size[1]),
            ],
        },
        GradientGeometry::Conic { from, center } => acacia_ui_paint::GradientGeometry::Conic {
            from: acacia_ui_api::UiAngle::radians(from.radians()),
            center: [
                center_fraction(center.x, size[0]),
                center_fraction(center.y, size[1]),
            ],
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
        BackgroundPositionAxis::Offset(length) | BackgroundPositionAxis::Start(length) => {
            resolve_lp(&length, extent)
        }
        BackgroundPositionAxis::End(length) => extent - resolve_lp(&length, extent),
    };
    offset / extent
}
