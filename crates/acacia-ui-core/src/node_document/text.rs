//! Writable text slots derived from authored children.

use uuid::Uuid;

/// One element whose text a consumer may replace.
///
/// A slot exists only where replacing the text is unambiguous: the element
/// holds no element children and at most one run of authored text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UITextSlotDef {
    /// The element that owns the slot.
    pub element: Uuid,
    /// The authored text node the slot writes, or `None` when the element was
    /// authored empty.
    pub text: Option<Uuid>,
}

/// The writable text slot an element's children form, or `None` when replacing
/// its text would delete authored content.
pub fn writable_text_slot<T>(children: impl IntoIterator<Item = (T, bool)>) -> Option<Option<T>> {
    let mut text = None;
    for (child, is_text) in children {
        if !is_text || text.is_some() {
            return None;
        }
        text = Some(child);
    }
    Some(text)
}
