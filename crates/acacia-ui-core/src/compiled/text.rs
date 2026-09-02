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
