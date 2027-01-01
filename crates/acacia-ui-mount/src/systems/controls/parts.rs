//! Laid-out part boxes for built-in native form controls (`appearance: auto`).

use acacia_core::{Color, Entity, Rect};
use acacia_ecs::World;
use acacia_text::Direction;
use acacia_ui_controls::ProgressDisplay;
use acacia_ui_style::{Appearance, BackgroundImage, ComputedStyle, Corners, LengthPercentage};

use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::geometry_cache::NodeGeometry;
use crate::mounted::MountedUIInstance;

use super::{
    CONTROL_KNOB, ControlKind, absolute_layout_rect, control_accent, control_kind, fill_rect, paint_color,
    slider_fraction,
};

/// The groove a range input draws across its content box.
const SLIDER_GROOVE_HEIGHT: f32 = 4.0;
/// A neutral groove that reads on light and dark surfaces alike.
const SLIDER_GROOVE: Color = Color::new(0.5, 0.5, 0.55, 0.35);
/// The side of the round thumb, whatever the height of the input.
const SLIDER_THUMB_SIDE: f32 = 12.0;

/// One laid-out control part ready for full CSS box emission.
#[derive(Debug, Clone)]
pub struct ControlPartBox {
    pub layout: Rect,
    pub style: ComputedStyle,
    pub opacity: f32,
}

pub(crate) fn color_from_rgba(rgba: [f32; 4]) -> Color {
    acacia_core::engine::color(rgba[0], rgba[1], rgba[2], rgba[3])
}

fn set_uniform_radius(style: &mut ComputedStyle, radius: LengthPercentage) {
    let corners = Corners::all(radius);
    style.border_radius = corners.clone();
    style.border_radius_y = corners;
}

/// The groove rectangle of a range input: centred in its content box
/// `content`, and no higher than it.
pub(crate) fn slider_track_rect(content: &Rect) -> Rect {
    let height = SLIDER_GROOVE_HEIGHT.min(content.height());
    acacia_core::engine::rect(
        content.x(),
        content.y() + (content.height() - height) * 0.5,
        content.width(),
        height,
    )
}

/// The side of range input `idx`'s thumb, or `None` when it shows no thumb.
pub(crate) fn slider_thumb_side(view: UITreeView<'_, '_>, idx: Entity) -> Option<f32> {
    (view.style(idx).appearance != Appearance::None).then_some(SLIDER_THUMB_SIDE)
}

/// Where the thumb's centre travels as `(start, length)` along x.
pub(crate) fn slider_travel(track: &Rect, knob: f32) -> (f32, f32) {
    let start = track.x() + knob * 0.5;
    (start, (track.width() - knob).max(0.0))
}

/// The x of the thumb's centre for the slider's current value.
fn slider_thumb_center(view: UITreeView<'_, '_>, idx: Entity, track: &Rect, knob: f32) -> f32 {
    let (start, length) = slider_travel(track, knob);
    let fraction = slider_fraction(view, idx);
    if view.style(idx).direction == Direction::Rtl {
        start + length * (1.0 - fraction)
    } else {
        start + length * fraction
    }
}

fn slider_thumb_rect_in(view: UITreeView<'_, '_>, idx: Entity, track: &Rect) -> Option<Rect> {
    let side = slider_thumb_side(view, idx)?;
    let center_x = slider_thumb_center(view, idx, track, side);
    let center_y = track.y() + track.height() * 0.5;
    Some(acacia_core::engine::rect(
        center_x - side * 0.5,
        center_y - side * 0.5,
        side,
        side,
    ))
}

/// The laid-out thumb rectangle of range input `idx` in canvas coordinates,
/// or `None` when the node is not a range input or hides its thumb.
pub fn slider_thumb_rect(world: &World, state: &MountedUIInstance, idx: Entity) -> Option<Rect> {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    if control_kind(view, idx) != Some(ControlKind::Slider) {
        return None;
    }
    let rect = absolute_layout_rect(world, state, idx)?;
    let node = view.taffy_node(idx)?;
    let content = crate::systems::coordinates::content_rect(&state.layout_tree, node, rect);
    slider_thumb_rect_in(view, idx, &slider_track_rect(&content))
}

/// Build the laid-out groove, fill and thumb boxes for `<input type="range">`
/// in paint order. An input no higher than the groove whose own background
/// shows is the groove itself, so it gets none.
pub(crate) fn slider_parts(view: UITreeView<'_, '_>, idx: Entity, content: &Rect, opacity: f32) -> Vec<ControlPartBox> {
    let owner = view.style(idx);
    if owner.appearance == Appearance::None {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(3);
    let track = slider_track_rect(content);
    let mut part = |layout: Rect, color: Color, radius: LengthPercentage| {
        let mut style = ComputedStyle {
            background_color: color,
            ..ComputedStyle::default()
        };
        set_uniform_radius(&mut style, radius);
        out.push(ControlPartBox { layout, style, opacity });
    };
    let groove_radius = LengthPercentage::Px(track.height() * 0.5);
    let has_background = owner.background_color.a() > 0.0
        || owner
            .background_image
            .iter()
            .any(|image| *image != BackgroundImage::None);
    let own_groove = content.height() <= SLIDER_GROOVE_HEIGHT && has_background;
    if !own_groove && track.width() > 0.0 && track.height() > 0.0 {
        part(track, SLIDER_GROOVE, groove_radius);
    }

    let knob = slider_thumb_side(view, idx).unwrap_or(0.0);
    let center = slider_thumb_center(view, idx, &track, knob);
    let rtl = owner.direction == Direction::Rtl;
    let fill_width = if rtl {
        track.x() + track.width() - center
    } else {
        center - track.x()
    }
    .clamp(0.0, track.width());

    if fill_width > 0.0 && track.height() > 0.0 {
        let fill_rect = acacia_core::engine::rect(
            if rtl {
                track.x() + track.width() - fill_width
            } else {
                track.x()
            },
            track.y(),
            fill_width,
            track.height(),
        );
        part(fill_rect, color_from_rgba(control_accent(owner)), groove_radius);
    }

    if let Some(thumb_rect) = slider_thumb_rect_in(view, idx, &track) {
        part(
            thumb_rect,
            color_from_rgba(CONTROL_KNOB),
            LengthPercentage::Percent(50.0),
        );
    }

    out
}

fn checkmark_box_part(
    view: UITreeView<'_, '_>,
    idx: Entity,
    kind: ControlKind,
    content: &Rect,
    opacity: f32,
) -> Option<ControlPartBox> {
    if kind != ControlKind::Radio || !view.is_checked(idx) {
        return None;
    }
    let owner = view.style(idx);
    if owner.appearance == Appearance::None {
        return None;
    }
    let min_side = content.width().min(content.height());
    if min_side <= 0.0 {
        return None;
    }
    let side = (min_side * 0.5).max(4.0).min(min_side);
    let mut style = ComputedStyle {
        background_color: color_from_rgba(control_accent(owner)),
        ..ComputedStyle::default()
    };
    set_uniform_radius(&mut style, LengthPercentage::Percent(50.0));
    let layout = acacia_core::engine::rect(
        content.x() + (content.width() - side) * 0.5,
        content.y() + (content.height() - side) * 0.5,
        side,
        side,
    );
    Some(ControlPartBox { layout, style, opacity })
}

/// Append indeterminate dashes or `auto` inset fills for `<input type="checkbox">`.
pub(crate) fn append_checkbox_mark(
    geo: &mut NodeGeometry,
    view: UITreeView<'_, '_>,
    idx: Entity,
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
    if owner.appearance == Appearance::None {
        return;
    }
    let min_side = content.width().min(content.height());
    if min_side <= 0.0 {
        return;
    }

    if indeterminate {
        let color = color_from_rgba(control_accent(owner));
        let bar_w = (content.width() * 0.6).max(4.0).min(content.width());
        let bar_h = (min_side * 0.16).clamp(1.5, 3.0).min(content.height());
        geo.control_rects.push(fill_rect(
            content.x() + (content.width() - bar_w) * 0.5,
            content.y() + (content.height() - bar_h) * 0.5,
            bar_w,
            bar_h,
            paint_color([color.r(), color.g(), color.b(), color.a()], opacity),
        ));
        return;
    }

    let inset = (layout.width().min(layout.height()) * 0.3).max(0.0);
    let width = (layout.width() - 2.0 * inset).max(0.0);
    let height = (layout.height() - 2.0 * inset).max(0.0);
    if width > 0.0 && height > 0.0 {
        geo.control_rects.push(fill_rect(
            layout.x() + inset,
            layout.y() + inset,
            width,
            height,
            paint_color(control_accent(owner), opacity),
        ));
    }
}

/// Build the laid-out fill box for `<progress>` in paint order.
fn progress_parts(view: UITreeView<'_, '_>, idx: Entity, content: &Rect, opacity: f32) -> Vec<ControlPartBox> {
    let Some(display) = super::progress::display(view, idx) else {
        return Vec::new();
    };
    let owner = view.style(idx);
    if owner.appearance == Appearance::None {
        return Vec::new();
    }

    let (fill_width, weight) = match display {
        ProgressDisplay::Determinate(fraction) => (content.width() * fraction, 1.0),
        ProgressDisplay::Indeterminate => (content.width(), super::progress::INDETERMINATE_ALPHA),
    };
    if fill_width <= 0.0 || content.height() <= 0.0 {
        return Vec::new();
    }
    let rtl = owner.direction == Direction::Rtl;
    let fill_rect = acacia_core::engine::rect(
        if rtl {
            content.x() + content.width() - fill_width
        } else {
            content.x()
        },
        content.y(),
        fill_width,
        content.height(),
    );
    let style = ComputedStyle {
        background_color: color_from_rgba(control_accent(owner)),
        ..ComputedStyle::default()
    };
    vec![ControlPartBox {
        layout: fill_rect,
        style,
        opacity: opacity * weight,
    }]
}

/// All full-box styled pseudo-element parts a control emits for `acacia-ui-draw`.
pub fn control_part_boxes(
    view: UITreeView<'_, '_>,
    idx: Entity,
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
