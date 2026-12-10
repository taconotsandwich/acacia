//! What a progress bar draws.
//!
//! `<progress>` reports how far along work is, and it is the one control
//! element nothing can press: it holds a value it is given and takes no input
//! of its own. Its track is derived from that value and painted over its own
//! box, so a bar is one authored element rather than a track and a fill an
//! author has to keep in step, and nothing about it is written into the
//! document. `::slider-track` and `::slider-fill` restyle the two.

use acacia_core::Rect;
use acacia_ui_controls::ProgressDisplay;

use crate::geometry_cache::NodeGeometry;
use crate::mounted::MountedDom;

use acacia_ui_style::PseudoElement;

use super::{control_accent, control_range, control_value, part_rect};

/// The tag a progress bar is written with.
const PROGRESS_TAG: &str = "progress";

/// The weight the whole track is drawn at while a bar cannot say how far along
/// it is: enough to read as work under way, and plainly not a full bar.
const INDETERMINATE_ALPHA: f32 = 0.4;

/// Whether this node is a progress bar.
pub(crate) fn is_progress(view: MountedDom<'_>, idx: u32) -> bool {
    view.node(idx).tag == PROGRESS_TAG
}

/// What the bar at `idx` shows, or `None` when it is not a bar at all.
pub fn display(view: MountedDom<'_>, idx: u32) -> Option<ProgressDisplay> {
    if !is_progress(view, idx) {
        return None;
    }
    let (min, max) = control_range(view, idx);
    Some(acacia_ui_controls::progress_display(
        min,
        max,
        control_value(view, idx),
        view.is_indeterminate(idx),
    ))
}

/// Append the parts a progress bar paints over its own box: the track its
/// `::slider-track` rule paints, then the filled part of the track, or the
/// whole track at reduced weight while it cannot say how far along it is.
///
/// Nothing here moves on its own. An indeterminate bar is drawn the same way on
/// every frame rather than swept along by a clock, so what a frame paints
/// follows from the document alone and two runs of one frame draw one picture.
pub(super) fn append_parts(geo: &mut NodeGeometry, view: MountedDom<'_>, idx: u32, layout: &Rect, opacity: f32) {
    let (width, weight) = match display(view, idx) {
        Some(ProgressDisplay::Determinate(fraction)) => (layout.width * fraction, 1.0),
        Some(ProgressDisplay::Indeterminate) => (layout.width, INDETERMINATE_ALPHA),
        None => return,
    };
    let track = [layout.x, layout.y, layout.width, layout.height];
    geo.control_rects
        .extend(part_rect(view, idx, PseudoElement::SliderTrack, track, None, opacity));
    if width <= 0.0 || layout.height <= 0.0 {
        return;
    }
    let fill = [layout.x, layout.y, width, layout.height];
    geo.control_rects.extend(part_rect(
        view,
        idx,
        PseudoElement::SliderFill,
        fill,
        Some(control_accent(view.style(idx))),
        opacity * weight,
    ));
}
