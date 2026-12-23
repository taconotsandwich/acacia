//! What a write is refused for by its arguments alone. The writes ask here,
//! and so does code that queues one, while its caller can still be told.

use std::ops::Range;

use acacia_ui_api::UICommandError;

use super::UIDrawItem;
use crate::mounted::UISelectionKey;

/// Whether a numeric control can hold `value`.
pub fn number(value: f64) -> Result<(), UICommandError> {
    accept(value.is_finite())
}

/// Whether a box can scroll to `offset`.
pub fn scroll_offset(offset: [f32; 2]) -> Result<(), UICommandError> {
    accept(offset.iter().all(|value| value.is_finite()))
}

/// Whether `index` can name an option.
pub fn selected_index(index: Option<i64>) -> Result<(), UICommandError> {
    accept(index.is_none_or(|index| index >= 0))
}

/// Whether `keys` can be selected together.
pub fn selected_keys(keys: &[UISelectionKey]) -> Result<(), UICommandError> {
    accept(
        !keys
            .iter()
            .enumerate()
            .any(|(position, key)| keys[position + 1..].contains(key)),
    )
}

/// Whether `ranges` run forwards without overlapping.
pub fn text_ranges<'a>(ranges: impl IntoIterator<Item = &'a Range<usize>>) -> Result<(), UICommandError> {
    let mut reached = 0;
    for range in ranges {
        accept(range.start >= reached && range.end >= range.start)?;
        reached = range.end;
    }
    Ok(())
}

/// Whether a canvas element can draw every one of `items`.
pub fn draw_items(items: &[UIDrawItem]) -> Result<(), UICommandError> {
    accept(items.iter().all(UIDrawItem::drawable))
}

fn accept(accepted: bool) -> Result<(), UICommandError> {
    if accepted {
        Ok(())
    } else {
        Err(UICommandError::WrongValueKind)
    }
}
