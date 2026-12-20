//! Laid-out pseudo-element part boxes for native form controls.
//!
//! Range inputs (`::slider-track`, `::slider-fill`, `::slider-thumb`) compute
//! their part geometry and resolved styles here so `acacia-ui-draw` can emit
//! full CSS box visuals (shadows, backgrounds, gradients, borders, outlines)
//! while `acacia-ui-input` shares the exact same track and thumb rects for
//! pointer mapping and part hover/active states.

use acacia_core::{Color, Rect};
use acacia_text::Direction;
use acacia_ui_controls::ProgressDisplay;
use acacia_ui_paint::UIRectInstance;
use acacia_ui_style::{
    Appearance, BackgroundImage, BorderStyle, ComputedStyle, Corners, Display, GeneratedContent, LengthPercentage,
    LengthPercentageAuto, OutlineStyle, PseudoElement, Visibility,
};

use crate::geometry_cache::NodeGeometry;
use crate::mounted::{MountedDom, MountedUIInstance};

use super::{
    CONTROL_KNOB, ControlKind, absolute_layout_rect, control_accent, control_kind, fill_rect, paint_color,
    slider_fraction,
};

/// Neutral groove fallback for an `appearance: base` range track when the
/// author did not declare a track surface.
const BASE_SLIDER_TRACK: Color = Color::new(0.5, 0.5, 0.55, 0.35);

/// One laid-out control pseudo-element part ready for full CSS box emission.
#[derive(Debug, Clone)]
pub struct ControlPartBox {
    pub slot: PseudoElement,
    pub layout: Rect,
    pub style: ComputedStyle,
    pub opacity: f32,
}

pub(crate) fn resolve_part_length(value: LengthPercentageAuto, basis: f32, default: f32) -> f32 {
    match value {
        LengthPercentageAuto::Px(px) => px.max(0.0),
        LengthPercentageAuto::Percent(pct) => (basis * pct / 100.0).max(0.0),
        LengthPercentageAuto::Calc(id) => id.evaluate(basis).max(0.0),
        _ => default.max(0.0),
    }
}

pub(crate) fn has_part_visuals(style: &ComputedStyle) -> bool {
    if style.background_color.a > 0.0
        || !style.box_shadow.is_empty()
        || !style.border_image.source.is_empty()
        || (style.outline_style != OutlineStyle::None && style.outline_width > 0.0)
    {
        return true;
    }
    if style
        .background_image
        .iter()
        .any(|image| !matches!(image, BackgroundImage::None))
    {
        return true;
    }
    let borders = [
        (style.border_style.top, style.border_width.top, style.border_color.top),
        (
            style.border_style.right,
            style.border_width.right,
            style.border_color.right,
        ),
        (
            style.border_style.bottom,
            style.border_width.bottom,
            style.border_color.bottom,
        ),
        (
            style.border_style.left,
            style.border_width.left,
            style.border_color.left,
        ),
    ];
    borders.iter().any(|(bs, bw, bc)| {
        !matches!(bs, BorderStyle::None | BorderStyle::Hidden)
            && bc.a > 0.0
            && match bw {
                LengthPercentage::Px(px) => *px > 0.0,
                LengthPercentage::Percent(pct) => *pct > 0.0,
                LengthPercentage::Calc(_) => true,
            }
    })
}

pub(crate) fn color_from_rgba(rgba: [f32; 4]) -> Color {
    Color::new(rgba[0], rgba[1], rgba[2], rgba[3])
}

fn set_uniform_radius(style: &mut ComputedStyle, radius: LengthPercentage) {
    let corners = Corners::all(radius);
    style.border_radius = corners.clone();
    style.border_radius_y = corners;
}

/// The groove rectangle of a range input inside its content box `content`.
///
/// Respects explicit `width` and `height` on `::slider-track`, centering the
/// track within the input's content box. Under `appearance: base` an auto
/// height defaults to a thin centered groove; under `auto` it fills the box.
pub(crate) fn slider_track_rect(view: MountedDom<'_>, idx: u32, content: &Rect) -> Rect {
    let owner = view.style(idx);
    let part = view.parts.get(idx, PseudoElement::SliderTrack);
    let width = part.map_or(content.width, |p| {
        resolve_part_length(p.width, content.width, content.width)
    });
    let default_height = if owner.appearance == Appearance::Base {
        (content.height * 0.25).max(4.0).min(content.height)
    } else {
        content.height
    };
    let height = part.map_or(default_height, |p| {
        resolve_part_length(p.height, content.height, default_height)
    });
    Rect {
        x: content.x + (content.width - width) * 0.5,
        y: content.y + (content.height - height) * 0.5,
        width,
        height,
    }
}

/// The `(width, height)` of range input `idx`'s `::slider-thumb`, or `None`
/// when it shows no thumb.
pub(crate) fn slider_thumb_size(view: MountedDom<'_>, idx: u32, content: &Rect) -> Option<(f32, f32)> {
    let owner = view.style(idx);
    let thumb = view.parts.get(idx, PseudoElement::SliderThumb);
    if thumb.is_some_and(|p| p.display == Display::None || p.visibility != Visibility::Visible) {
        return None;
    }
    if owner.appearance == Appearance::None && thumb.is_none() {
        return None;
    }
    let default_knob = if owner.appearance == Appearance::Base {
        12.0
    } else {
        (content.height * 2.0).max(12.0)
    };
    let width = thumb.map_or(default_knob, |p| {
        resolve_part_length(p.width, content.width, default_knob)
    });
    let height = thumb.map_or(default_knob, |p| {
        resolve_part_length(p.height, content.height, default_knob)
    });
    (width > 0.0 && height > 0.0).then_some((width, height))
}

/// Where the thumb's centre travels as `(start, length)` along x: the
/// `::slider-track`'s content box less half a `knob` at either end, so a
/// thumb at either end of the range stays inside the track, as a browser's
/// does.
pub(crate) fn slider_travel(view: MountedDom<'_>, idx: u32, track: &Rect, knob: f32) -> (f32, f32) {
    let (left, right) = view
        .parts
        .get(idx, PseudoElement::SliderTrack)
        .map_or((0.0, 0.0), |part| {
            let border = |style: BorderStyle, width: LengthPercentage| {
                if matches!(style, BorderStyle::None | BorderStyle::Hidden) {
                    0.0
                } else {
                    width.resolve(track.width).max(0.0)
                }
            };
            (
                border(part.border_style.left, part.border_width.left)
                    + part.padding.left.resolve(track.width).max(0.0),
                border(part.border_style.right, part.border_width.right)
                    + part.padding.right.resolve(track.width).max(0.0),
            )
        });
    let start = track.x + left + knob * 0.5;
    (start, (track.width - left - right - knob).max(0.0))
}

/// The x of the thumb's centre for the slider's current value.
fn slider_thumb_center(view: MountedDom<'_>, idx: u32, track: &Rect, knob: f32) -> f32 {
    let (start, length) = slider_travel(view, idx, track, knob);
    let fraction = slider_fraction(view, idx);
    if view.style(idx).direction == Direction::Rtl {
        start + length * (1.0 - fraction)
    } else {
        start + length * fraction
    }
}

fn slider_thumb_rect_in(view: MountedDom<'_>, idx: u32, content: &Rect, track: &Rect) -> Option<Rect> {
    let (width, height) = slider_thumb_size(view, idx, content)?;
    let center_x = slider_thumb_center(view, idx, track, width);
    let center_y = track.y + track.height * 0.5;
    Some(Rect {
        x: center_x - width * 0.5,
        y: center_y - height * 0.5,
        width,
        height,
    })
}

/// The laid-out `::slider-thumb` rectangle of range input `idx` in canvas
/// coordinates, or `None` when the node is not a range input or hides its thumb.
pub fn slider_thumb_rect(state: &MountedUIInstance, idx: u32) -> Option<Rect> {
    let view = state.view();
    if control_kind(view, idx) != Some(ControlKind::Slider) {
        return None;
    }
    let rect = absolute_layout_rect(state, idx)?;
    let node = view.live_node(idx)?.state().taffy_node?;
    let content = crate::systems::coordinates::content_rect(&state.layout_tree, node, rect);
    let track = slider_track_rect(view, idx, &content);
    slider_thumb_rect_in(view, idx, &content, &track)
}

/// Build the laid-out `::slider-track`, `::slider-fill`, and `::slider-thumb`
/// boxes for `<input type="range">` in paint order.
pub(crate) fn slider_parts(view: MountedDom<'_>, idx: u32, content: &Rect, opacity: f32) -> Vec<ControlPartBox> {
    let owner = view.style(idx);
    let appearance = owner.appearance;
    let track_part = view.parts.get(idx, PseudoElement::SliderTrack);
    let fill_part = view.parts.get(idx, PseudoElement::SliderFill);
    let thumb_part = view.parts.get(idx, PseudoElement::SliderThumb);
    if appearance == Appearance::None && track_part.is_none() && fill_part.is_none() && thumb_part.is_none() {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(3);
    let track = slider_track_rect(view, idx, content);
    let knob = slider_thumb_size(view, idx, content).map_or(0.0, |(width, _)| width);
    let center = slider_thumb_center(view, idx, &track, knob);
    let rtl = owner.direction == Direction::Rtl;
    // The fill runs from where the range starts to the thumb's centre.
    let fill_width = if rtl {
        track.x + track.width - center
    } else {
        center - track.x
    }
    .clamp(0.0, track.width);

    // 1. Track
    let track_hidden = track_part.is_some_and(|p| p.display == Display::None || p.visibility != Visibility::Visible);
    if !track_hidden && track.width > 0.0 && track.height > 0.0 {
        let mut style = track_part.cloned().unwrap_or_default();
        if !has_part_visuals(&style) && appearance == Appearance::Base {
            style.background_color = BASE_SLIDER_TRACK;
            if track_part.is_none() {
                set_uniform_radius(&mut style, LengthPercentage::Px(track.height * 0.5));
            }
        }
        if has_part_visuals(&style) {
            let part_opacity = opacity * style.opacity;
            out.push(ControlPartBox {
                slot: PseudoElement::SliderTrack,
                layout: track,
                style,
                opacity: part_opacity,
            });
        }
    }

    // 2. Fill
    let fill_hidden = fill_part.is_some_and(|p| p.display == Display::None || p.visibility != Visibility::Visible);
    if !fill_hidden && (appearance != Appearance::None || fill_part.is_some()) && fill_width > 0.0 {
        let fill_height = fill_part.map_or(track.height, |p| {
            resolve_part_length(p.height, track.height, track.height)
        });
        if fill_height > 0.0 {
            let fill_rect = Rect {
                x: if rtl {
                    track.x + track.width - fill_width
                } else {
                    track.x
                },
                y: track.y + (track.height - fill_height) * 0.5,
                width: fill_width,
                height: fill_height,
            };
            let mut style = fill_part.cloned().unwrap_or_default();
            if !has_part_visuals(&style) && appearance != Appearance::None {
                style.background_color = color_from_rgba(control_accent(owner));
                if fill_part.is_none() && appearance == Appearance::Base {
                    set_uniform_radius(&mut style, LengthPercentage::Px(fill_height * 0.5));
                }
            }
            if has_part_visuals(&style) {
                let part_opacity = opacity * style.opacity;
                out.push(ControlPartBox {
                    slot: PseudoElement::SliderFill,
                    layout: fill_rect,
                    style,
                    opacity: part_opacity,
                });
            }
        }
    }

    // 3. Thumb
    if let Some(thumb_rect) = slider_thumb_rect_in(view, idx, content, &track) {
        let mut style = thumb_part.cloned().unwrap_or_default();
        if !has_part_visuals(&style) && appearance != Appearance::None {
            style.background_color = color_from_rgba(CONTROL_KNOB);
            if thumb_part.is_none() && appearance == Appearance::Base {
                set_uniform_radius(&mut style, LengthPercentage::Percent(50.0));
            }
        }
        if has_part_visuals(&style) {
            let part_opacity = opacity * style.opacity;
            out.push(ControlPartBox {
                slot: PseudoElement::SliderThumb,
                layout: thumb_rect,
                style,
                opacity: part_opacity,
            });
        }
    }

    out
}

fn checkmark_hidden(part: Option<&ComputedStyle>) -> bool {
    part.is_some_and(|p| {
        p.display == Display::None || p.visibility != Visibility::Visible || matches!(p.content, GeneratedContent::None)
    })
}

fn mark_color_for(owner: &ComputedStyle, part: Option<&ComputedStyle>) -> Color {
    if let Some(p) = part {
        Color::new(p.color.r, p.color.g, p.color.b, p.color.a * p.opacity)
    } else if owner.appearance == Appearance::Base && has_part_visuals(owner) {
        owner.color
    } else {
        color_from_rgba(control_accent(owner))
    }
}

fn checkmark_box_part(
    view: MountedDom<'_>,
    idx: u32,
    kind: ControlKind,
    content: &Rect,
    opacity: f32,
) -> Option<ControlPartBox> {
    let checked = view.is_checked(idx);
    let indeterminate = kind == ControlKind::Toggle && view.is_indeterminate(idx);
    if !checked && !indeterminate {
        return None;
    }
    let owner = view.style(idx);
    let part = view.parts.get(idx, PseudoElement::Checkmark);
    if checkmark_hidden(part) || (owner.appearance == Appearance::None && part.is_none()) {
        return None;
    }
    let min_side = content.width.min(content.height);
    if min_side <= 0.0 {
        return None;
    }

    if let Some(p) = part
        && has_part_visuals(p)
    {
        let default_side = if kind == ControlKind::Radio {
            (min_side * 0.5).max(4.0).min(min_side)
        } else {
            (min_side * 0.4).max(4.0).min(min_side)
        };
        let width = resolve_part_length(p.width, content.width, default_side);
        let height = resolve_part_length(p.height, content.height, default_side);
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        let layout = Rect {
            x: content.x + (content.width - width) * 0.5,
            y: content.y + (content.height - height) * 0.5,
            width,
            height,
        };
        return Some(ControlPartBox {
            slot: PseudoElement::Checkmark,
            layout,
            style: p.clone(),
            opacity: opacity * p.opacity,
        });
    }

    if kind == ControlKind::Radio {
        let default_side = (min_side * 0.5).max(4.0).min(min_side);
        let width = part.map_or(default_side, |p| {
            resolve_part_length(p.width, content.width, default_side)
        });
        let height = part.map_or(default_side, |p| {
            resolve_part_length(p.height, content.height, default_side)
        });
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        let mut style = part.cloned().unwrap_or_default();
        style.background_color = mark_color_for(owner, part);
        set_uniform_radius(&mut style, LengthPercentage::Percent(50.0));
        let layout = Rect {
            x: content.x + (content.width - width) * 0.5,
            y: content.y + (content.height - height) * 0.5,
            width,
            height,
        };
        return Some(ControlPartBox {
            slot: PseudoElement::Checkmark,
            layout,
            style,
            opacity,
        });
    }

    None
}

/// Append stroke-based checkmark ticks, indeterminate dashes, or legacy `auto`
/// inset fills for `<input type="checkbox">` when `::checkmark` is not a box.
pub(crate) fn append_checkbox_mark(
    geo: &mut NodeGeometry,
    view: MountedDom<'_>,
    idx: u32,
    layout: &Rect,
    content: &Rect,
    opacity: f32,
) {
    let checked = view.is_checked(idx);
    let indeterminate = view.is_indeterminate(idx);
    if !checked && !indeterminate {
        return;
    }
    let owner = view.style(idx);
    let part = view.parts.get(idx, PseudoElement::Checkmark);
    if checkmark_hidden(part) || (owner.appearance == Appearance::None && part.is_none()) {
        return;
    }
    if part.is_some_and(has_part_visuals) {
        return;
    }
    let min_side = content.width.min(content.height);
    if min_side <= 0.0 {
        return;
    }

    if indeterminate {
        let color = mark_color_for(owner, part);
        let bar_w = (content.width * 0.6).max(4.0).min(content.width);
        let bar_h = (min_side * 0.16).clamp(1.5, 3.0).min(content.height);
        geo.control_rects.push(fill_rect(
            content.x + (content.width - bar_w) * 0.5,
            content.y + (content.height - bar_h) * 0.5,
            bar_w,
            bar_h,
            paint_color([color.r, color.g, color.b, color.a], opacity),
        ));
        return;
    }

    if owner.appearance == Appearance::Auto && part.is_none() {
        let inset = (layout.width.min(layout.height) * 0.3).max(0.0);
        let width = (layout.width - 2.0 * inset).max(0.0);
        let height = (layout.height - 2.0 * inset).max(0.0);
        if width > 0.0 && height > 0.0 {
            geo.control_rects.push(fill_rect(
                layout.x + inset,
                layout.y + inset,
                width,
                height,
                paint_color(control_accent(owner), opacity),
            ));
        }
        return;
    }

    let color = mark_color_for(owner, part);
    let rgba = paint_color([color.r, color.g, color.b, color.a], opacity);
    let size = (min_side * 0.62).max(6.0).min(min_side);
    let left = content.x + (content.width - size) * 0.5;
    let top = content.y + (content.height - size) * 0.5;
    let stroke = (size * 0.18).clamp(1.5, 2.5);
    let half = stroke * 0.5;
    let strokes: [([f32; 2], [f32; 2]); 2] = [([0.08, 0.55], [0.38, 0.85]), ([0.38, 0.85], [0.92, 0.18])];
    for (from, to) in strokes {
        let steps = ((to[0] - from[0]).abs().max((to[1] - from[1]).abs()) * size).ceil() as u32;
        for step in 0..=steps {
            let along = step as f32 / steps.max(1) as f32;
            let x = left + (from[0] + (to[0] - from[0]) * along) * size;
            let y = top + (from[1] + (to[1] - from[1]) * along) * size;
            geo.control_rects
                .push(UIRectInstance::solid([x - half, y - half], [stroke, stroke], rgba));
        }
    }
}

/// Build the laid-out `::slider-track` and `::slider-fill` boxes for
/// `<progress>` in paint order.
fn progress_parts(view: MountedDom<'_>, idx: u32, content: &Rect, opacity: f32) -> Vec<ControlPartBox> {
    let Some(display) = super::progress::display(view, idx) else {
        return Vec::new();
    };
    let owner = view.style(idx);
    let appearance = owner.appearance;
    let track_part = view.parts.get(idx, PseudoElement::SliderTrack);
    let fill_part = view.parts.get(idx, PseudoElement::SliderFill);
    if appearance == Appearance::None && track_part.is_none() && fill_part.is_none() {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(2);
    let track_width = track_part.map_or(content.width, |p| {
        resolve_part_length(p.width, content.width, content.width)
    });
    let track_height = track_part.map_or(content.height, |p| {
        resolve_part_length(p.height, content.height, content.height)
    });
    let track = Rect {
        x: content.x + (content.width - track_width) * 0.5,
        y: content.y + (content.height - track_height) * 0.5,
        width: track_width,
        height: track_height,
    };

    // 1. Track
    let track_hidden = track_part.is_some_and(|p| p.display == Display::None || p.visibility != Visibility::Visible);
    if !track_hidden && track.width > 0.0 && track.height > 0.0 {
        let mut style = track_part.cloned().unwrap_or_default();
        if !has_part_visuals(&style) && appearance == Appearance::Base {
            style.background_color = BASE_SLIDER_TRACK;
            if track_part.is_none() {
                set_uniform_radius(&mut style, LengthPercentage::Px(track.height * 0.5));
            }
        }
        if has_part_visuals(&style) {
            let part_opacity = opacity * style.opacity;
            out.push(ControlPartBox {
                slot: PseudoElement::SliderTrack,
                layout: track,
                style,
                opacity: part_opacity,
            });
        }
    }

    // 2. Fill
    let fill_hidden = fill_part.is_some_and(|p| p.display == Display::None || p.visibility != Visibility::Visible);
    if !fill_hidden && (appearance != Appearance::None || fill_part.is_some()) {
        let (fill_width, weight) = match display {
            ProgressDisplay::Determinate(fraction) => (track.width * fraction, 1.0),
            ProgressDisplay::Indeterminate => {
                let explicit_width = fill_part.is_some_and(|p| !matches!(p.width, LengthPercentageAuto::Auto));
                let width = fill_part.map_or(track.width, |p| resolve_part_length(p.width, track.width, track.width));
                let weight = if explicit_width {
                    1.0
                } else {
                    super::progress::INDETERMINATE_ALPHA
                };
                (width, weight)
            }
        };
        let fill_height = fill_part.map_or(track.height, |p| {
            resolve_part_length(p.height, track.height, track.height)
        });
        if fill_width > 0.0 && fill_height > 0.0 {
            let rtl = owner.direction == Direction::Rtl;
            let fill_rect = Rect {
                x: if rtl {
                    track.x + track.width - fill_width
                } else {
                    track.x
                },
                y: track.y + (track.height - fill_height) * 0.5,
                width: fill_width,
                height: fill_height,
            };
            let mut style = fill_part.cloned().unwrap_or_default();
            if !has_part_visuals(&style) && appearance != Appearance::None {
                style.background_color = color_from_rgba(control_accent(owner));
                if fill_part.is_none() && appearance == Appearance::Base {
                    set_uniform_radius(&mut style, LengthPercentage::Px(fill_height * 0.5));
                }
            }
            if has_part_visuals(&style) {
                let part_opacity = opacity * style.opacity * weight;
                out.push(ControlPartBox {
                    slot: PseudoElement::SliderFill,
                    layout: fill_rect,
                    style,
                    opacity: part_opacity,
                });
            }
        }
    }

    out
}

/// All full-box styled pseudo-element parts a control emits for `acacia-ui-draw`.
pub fn control_part_boxes(
    view: MountedDom<'_>,
    idx: u32,
    _layout: &Rect,
    text_layout: &Rect,
    opacity: f32,
) -> Vec<ControlPartBox> {
    if super::progress::is_progress(view, idx) {
        return progress_parts(view, idx, text_layout, opacity);
    }
    match control_kind(view, idx) {
        Some(ControlKind::Slider) => slider_parts(view, idx, text_layout, opacity),
        Some(ControlKind::Color) => super::color::swatch_box(view, idx, text_layout, opacity)
            .into_iter()
            .collect(),
        Some(kind @ (ControlKind::Toggle | ControlKind::Radio)) => {
            checkmark_box_part(view, idx, kind, text_layout, opacity)
                .into_iter()
                .collect()
        }
        _ => Vec::new(),
    }
}
