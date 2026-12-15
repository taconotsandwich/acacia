//! The published per-frame view of mounted presentation state.

use crate::abi::{UIBool, UIExtent};
use crate::arena::UISliceRef;
use crate::binding::{UIBindingReadback, UICustomStateEntry};
use crate::command::UICommandResult;
use crate::ids::{UIDocumentInstanceId, UIElementId};
use crate::option::{UIOptionElementId, UIOptionElementRect, UIOptionI64};
use crate::value::{UICollectionKey, UIValue};

crate::abi_record! {
    /// Everything one mounted element publishes for a frame.
    pub struct UIElementSnapshot {
        /// Identity of the element.
        pub element: UIElementId,
        /// Mount generation this snapshot describes.
        pub mounted_generation: u32,
        /// One when the element is enabled.
        pub enabled: UIBool,
        /// One when the element is visible.
        pub visible: UIBool,
        /// One when the element or one of its descendants holds keyboard focus.
        pub focus_within: UIBool,
        /// The element's current value.
        pub value: UIValue,
        /// Selected index, for controls that select by position.
        pub selected_index: UIOptionI64,
        /// Selected keys, for controls that select by collection key.
        pub selected_keys: UISliceRef<UICollectionKey>,
        /// Custom presentation states currently set on the element.
        pub custom_states: UISliceRef<UICustomStateEntry>,
        /// Binding slots the element reads.
        pub bindings: UISliceRef<UIBindingReadback>,
        /// The element's box, when it has been laid out.
        pub rect: UIOptionElementRect,
        /// Horizontal scroll position, in logical units.
        pub scroll_x: f32,
        /// Vertical scroll position, in logical units.
        pub scroll_y: f32,
        /// Horizontal scrollable extent; never negative.
        pub scroll_extent_x: UIExtent,
        /// Vertical scrollable extent; never negative.
        pub scroll_extent_y: UIExtent,
    }
}

crate::abi_record! {
    /// One frame's published presentation state.
    pub struct UIPresentationSnapshot {
        /// Frame this snapshot describes.
        pub frame: u64,
        /// Document instance the elements belong to.
        pub document_instance: UIDocumentInstanceId,
        /// Focused element, when one is focused.
        pub focused: UIOptionElementId,
        /// Element snapshots in the owning message arena.
        pub elements: UISliceRef<UIElementSnapshot>,
        /// Results of the commands this frame retired.
        pub command_results: UISliceRef<UICommandResult>,
    }
}
