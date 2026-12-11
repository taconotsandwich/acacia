//! The runs of a text field's value a script draws in classes of their own.

use std::ops::Range;

use acacia_ui_api::{UiCommandError, UiElementId};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::RangeClass;
use acacia_ui_text::ClassedRange;

use super::element_of;
use crate::MountedUiInstance;
use crate::systems::controls::is_text_input;

/// Put `ranges` on a text field in place of the ones it had, reporting whether
/// that changed them. Each is a run of source bytes of the value the field
/// holds and the class it is drawn in; an empty list takes every range off.
///
/// The runs must be sorted, apart and on character boundaries of the value,
/// and every class one the document's stylesheet selects on its own with
/// nothing in it but colour, weight and decoration. Anything else refuses the
/// whole list, so a field never draws part of what a script asked for. A
/// class is read when it is put on, so a rule that changes after that changes
/// nothing until the ranges are put on again.
pub fn set_presentation_text_ranges(
    state: &mut MountedUiInstance,
    element: UiElementId,
    ranges: &[(Range<usize>, &str)],
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    if !is_text_input(state.view(), node) {
        return Err(UiCommandError::PropertyNotWritable);
    }
    let value = state.direct_text_content(node).unwrap_or_default();
    let mut reached = 0;
    let mut classed = Vec::with_capacity(ranges.len());
    for (source, class) in ranges {
        if source.start < reached
            || source.end < source.start
            || !value.is_char_boundary(source.start)
            || !value.is_char_boundary(source.end)
        {
            return Err(UiCommandError::WrongValueKind);
        }
        let class = RangeClass::resolve(&state.stylesheets, class).map_err(|error| {
            tracing::warn!("text-ranges refused: {error}");
            UiCommandError::WrongValueKind
        })?;
        classed.push(ClassedRange {
            source: source.clone(),
            class,
        });
        reached = source.end;
    }
    let mut live = state.live_node_mut(node).ok_or(crate::UiHandleRefusal::Stale)?;
    if live.state().text_ranges == classed {
        return Ok(false);
    }
    live.state_mut().text_ranges = classed;
    live.mark_dirty(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
    Ok(true)
}
