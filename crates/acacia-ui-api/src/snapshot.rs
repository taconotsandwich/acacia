//! The published per-frame view of mounted presentation state.

use crate::abi::{UiBool, UiExtent};
use crate::arena::UiSliceRef;
use crate::binding::{UiBindingReadback, UiCustomStateEntry};
use crate::command::UiCommandResult;
use crate::ids::{UiDocumentInstanceId, UiElementId};
use crate::option::{UiOptionElementId, UiOptionElementRect, UiOptionI64};
use crate::value::{UiCollectionKey, UiValue};

crate::abi_record! {
    /// Everything one mounted element publishes for a frame.
    pub struct UiElementSnapshot {
        /// Identity of the element.
        pub element: UiElementId,
        /// Mount generation this snapshot describes.
        pub mounted_generation: u32,
        /// One when the element is enabled.
        pub enabled: UiBool,
        /// One when the element is visible.
        pub visible: UiBool,
        /// One when the element or one of its descendants holds keyboard focus.
        pub focus_within: UiBool,
        /// The element's current value.
        pub value: UiValue,
        /// Selected index, for controls that select by position.
        pub selected_index: UiOptionI64,
        /// Selected keys, for controls that select by collection key.
        pub selected_keys: UiSliceRef<UiCollectionKey>,
        /// Custom presentation states currently set on the element.
        pub custom_states: UiSliceRef<UiCustomStateEntry>,
        /// Binding slots the element reads.
        pub bindings: UiSliceRef<UiBindingReadback>,
        /// The element's box, when it has been laid out.
        pub rect: UiOptionElementRect,
        /// Horizontal scroll position, in logical units.
        pub scroll_x: f32,
        /// Vertical scroll position, in logical units.
        pub scroll_y: f32,
        /// Horizontal scrollable extent; never negative.
        pub scroll_extent_x: UiExtent,
        /// Vertical scrollable extent; never negative.
        pub scroll_extent_y: UiExtent,
    }
}

crate::abi_record! {
    /// One frame's published presentation state.
    pub struct UiPresentationSnapshot {
        /// Frame this snapshot describes.
        pub frame: u64,
        /// Document instance the elements belong to.
        pub document_instance: UiDocumentInstanceId,
        /// Focused element, when one is focused.
        pub focused: UiOptionElementId,
        /// Element snapshots in the owning message arena.
        pub elements: UiSliceRef<UiElementSnapshot>,
        /// Results of the commands this frame retired.
        pub command_results: UiSliceRef<UiCommandResult>,
    }
}
