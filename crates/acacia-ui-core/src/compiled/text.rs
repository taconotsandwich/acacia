//! Writable text slots.

use serde::{Deserialize, Serialize};

use crate::compiled::node::CompiledNodeId;

/// One element whose text a consumer may replace.
///
/// A slot exists only where replacing the text is unambiguous: the element
/// holds no element children and at most one run of authored text. An element
/// with mixed content has no slot, so a text write is rejected at the API
/// boundary instead of silently deleting authored children.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledTextSlot {
    /// The element that owns the slot.
    pub element: CompiledNodeId,
    /// The authored text node the slot writes, or `None` when the element was
    /// authored empty.
    pub text: Option<CompiledNodeId>,
}

/// The writable text slot an element's children form, or `None` when replacing
/// its text would delete authored content.
///
/// `children` names each child and says whether it is text. The rule is stated
/// once here because both producers of a runtime document answer it: the
/// compiler for the documents it writes, and the runtime for the documents it
/// builds itself. A slot is `Some(None)` for an element authored empty, which
/// is writable because there is nothing there to lose.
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
