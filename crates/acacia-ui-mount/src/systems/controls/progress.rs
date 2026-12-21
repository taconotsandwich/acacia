//! What a `<progress>` element holds and displays.
//!
//! `<progress>` reports how far along work is using `value` and `max` only,
//! matching the HTML element: `max` defaults to `1.0` when omitted or not a
//! positive finite number, and the element is indeterminate whenever it has no
//! valid finite `value`. `::slider-track` and `::slider-fill` style its parts
//! through `parts::progress_parts`.

use acacia_core::Entity;
use acacia_ui_controls::ProgressDisplay;

use crate::ecs_dom::UITreeView;

/// The tag a progress bar is written with.
const PROGRESS_TAG: &str = "progress";

/// Alpha multiplier for the full-track fallback fill while a progress bar is
/// indeterminate, so it reads as work under way rather than a completed bar.
pub(crate) const INDETERMINATE_ALPHA: f32 = 0.4;

/// Whether this node is a progress bar.
pub(crate) fn is_progress(view: UITreeView<'_, '_>, idx: Entity) -> bool {
    view.tag(idx) == PROGRESS_TAG
}

/// The effective `max` of a `<progress>` element (`1.0` when absent, non-finite,
/// or `<= 0`).
pub(crate) fn max(view: UITreeView<'_, '_>, idx: Entity) -> f32 {
    view.value(idx, "max")
        .and_then(acacia_ui_controls::parse_value)
        .filter(|&value| value > 0.0)
        .unwrap_or(1.0)
}

/// The parsed finite `value` attribute of a `<progress>` element, or `None`
/// when absent or invalid.
pub(crate) fn raw_value(view: UITreeView<'_, '_>, idx: Entity) -> Option<f32> {
    view.value(idx, "value").and_then(acacia_ui_controls::parse_value)
}

/// The clamped determinate value of a `<progress>` element in `0.0..=max`, or
/// `None` when the element is indeterminate.
pub(crate) fn value(view: UITreeView<'_, '_>, idx: Entity) -> Option<f32> {
    let upper = max(view, idx);
    raw_value(view, idx).map(|v| v.clamp(0.0, upper))
}

/// Whether `idx` is an indeterminate `<progress>` element (no valid finite
/// `value`).
pub(crate) fn is_indeterminate(view: UITreeView<'_, '_>, idx: Entity) -> bool {
    is_progress(view, idx) && raw_value(view, idx).is_none()
}

/// What the bar at `idx` shows, or `None` when it is not a bar at all.
pub fn display(view: UITreeView<'_, '_>, idx: Entity) -> Option<ProgressDisplay> {
    if !is_progress(view, idx) {
        return None;
    }
    Some(acacia_ui_controls::progress_display(
        max(view, idx),
        raw_value(view, idx),
    ))
}
