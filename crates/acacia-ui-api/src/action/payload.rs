//! The closed payload union carried by every semantic action.
//!
//! A payload is a shape, not an identity: what happened is the event and phase
//! on the envelope, and several events share one shape. Publishing something
//! new therefore adds a row to the event table and leaves this union alone; a
//! shape is appended here only when no existing one can carry the facts.

use crate::abi::{AbiPayload8, UIReserved32};
use crate::ids::{UIActionId, UIElementId};
use crate::input::{UIPointerFacts, UIWheelDeltaMode};
use crate::navigation::UIPopupReason;
use crate::option::{UIOptionElementId, UIOptionValue};
use crate::value::UIValue;

crate::abi_record! {
    /// Mount state carried by the mount events.
    pub struct UIActionMount {
        /// Mount generation the element entered or left.
        pub mounted_generation: u32,
    }
}

crate::abi_record! {
    /// Wheel or trackpad movement carried by the scroll events.
    pub struct UIActionScroll {
        /// Horizontal movement in logical window units.
        pub delta_x: f32,
        /// Vertical movement in logical window units.
        pub delta_y: f32,
    }
}

crate::abi_record! {
    /// Semantic command carried by the command and submit events.
    pub struct UIActionCommand {
        /// Authored action name identifier.
        pub action: UIActionId,
        /// Authored argument, when the action carries one.
        pub argument: UIOptionValue,
    }
}

crate::abi_record! {
    /// Drag state carried by every drag event.
    pub struct UIActionDrag {
        /// Element the drag started from.
        pub source: UIElementId,
        /// Element currently under the pointer, when there is one.
        pub target: UIOptionElementId,
        /// Pointer driving the drag.
        pub facts: UIPointerFacts,
        /// Value being dragged.
        pub value: UIValue,
    }
}

crate::abi_record! {
    /// Popup state carried by the popup events.
    pub struct UIActionPopup {
        /// Popup that opened or closed.
        pub popup: UIElementId,
        /// Why it did.
        pub reason: UIPopupReason,
    }
}

crate::abi_record! {
    /// A wheel movement and the pointer at which it occurred.
    pub struct UIActionWheel {
        /// Pointer at the wheel event target.
        pub facts: UIPointerFacts,
        /// Horizontal delta, positive toward the right.
        pub delta_x: f32,
        /// Vertical delta, positive toward the bottom.
        pub delta_y: f32,
        /// Unit of both deltas.
        pub delta_mode: UIWheelDeltaMode,
        /// Must be zero.
        pub reserved: UIReserved32,
    }
}

crate::abi_union! {
    /// Everything one semantic action reports beyond its envelope.
    pub struct UIActionPayload {
        /// Which payload a [`UIActionPayload`] carries.
        kind: UIActionPayloadKind,
        /// Decoded payload of a [`UIActionPayload`].
        data: UIActionPayloadData,
        payload: AbiPayload8<120>,
        variants {
            /// Nothing beyond the envelope.
            None = 0,
            /// Mount and unmount state.
            Mount = 1 (mount: UIActionMount),
            /// Pointer facts.
            Pointer = 2 (facts: UIPointerFacts),
            /// Wheel or trackpad movement.
            Scroll = 3 (scroll: UIActionScroll),
            /// The element focus moved to or from.
            Focus = 5 (related: UIOptionElementId),
            /// The new value of the property the envelope's subject names.
            Value = 6 (value: UIValue),
            /// A semantic command and its argument.
            Command = 7 (command: UIActionCommand),
            /// Drag and drop state.
            Drag = 8 (drag: UIActionDrag),
            /// A popup opening or closing.
            Popup = 9 (popup: UIActionPopup),
            /// Wheel deltas in their input units.
            Wheel = 10 (wheel: UIActionWheel),
        }
    }
}

const _: () = {
    assert!(core::mem::size_of::<UIActionPayload>() == 128);
    assert!(core::mem::align_of::<UIActionPayload>() == 8);
};
