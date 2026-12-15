//! The closed payload union carried by every semantic action.
//!
//! A payload is a shape, not an identity: what happened is the event and phase
//! on the envelope, and several events share one shape. Publishing something
//! new therefore adds a row to the event table and leaves this union alone; a
//! shape is appended here only when no existing one can carry the facts.

use crate::abi::{AbiDecodeError, AbiPayload8, UiReserved32};
use crate::ids::{UiActionId, UiElementId};
use crate::input::{UiPointerFacts, UiWheelDeltaMode};
use crate::navigation::UiPopupReason;
use crate::option::{UiOptionElementId, UiOptionValue};
use crate::value::UiValue;

crate::abi_record! {
    /// Mount state carried by the mount events.
    pub struct UiActionMount {
        /// Mount generation the element entered or left.
        pub mounted_generation: u32,
    }
}

crate::abi_record! {
    /// Wheel or trackpad movement carried by the scroll events.
    pub struct UiActionScroll {
        /// Horizontal movement in logical window units.
        pub delta_x: f32,
        /// Vertical movement in logical window units.
        pub delta_y: f32,
    }
}

crate::abi_record! {
    /// Pinch state carried by the pinch events.
    pub struct UiActionPinch {
        /// Gesture center, horizontal, in logical window units.
        pub center_x: f32,
        /// Gesture center, vertical, in logical window units.
        pub center_y: f32,
        /// Scale relative to the gesture start; always positive.
        pub scale: f32,
        /// Rotation relative to the gesture start, in radians.
        pub rotation_radians: f32,
    }
    validate(this) {
        if this.scale <= 0.0 {
            return Err(AbiDecodeError::OutOfRange {
                record: "UiActionPinch",
                field: "scale",
            });
        }
    }
}

impl UiActionPinch {
    /// The neutral pinch state at `center`.
    pub const fn identity(center_x: f32, center_y: f32) -> Self {
        Self {
            center_x,
            center_y,
            scale: 1.0,
            rotation_radians: 0.0,
        }
    }
}

crate::abi_record! {
    /// Semantic command carried by the command and submit events.
    pub struct UiActionCommand {
        /// Authored action name identifier.
        pub action: UiActionId,
        /// Authored argument, when the action carries one.
        pub argument: UiOptionValue,
    }
}

crate::abi_record! {
    /// Drag state carried by every drag event.
    pub struct UiActionDrag {
        /// Element the drag started from.
        pub source: UiElementId,
        /// Element currently under the pointer, when there is one.
        pub target: UiOptionElementId,
        /// Pointer driving the drag.
        pub facts: UiPointerFacts,
        /// Value being dragged.
        pub value: UiValue,
    }
}

crate::abi_record! {
    /// Popup state carried by the popup events.
    pub struct UiActionPopup {
        /// Popup that opened or closed.
        pub popup: UiElementId,
        /// Why it did.
        pub reason: UiPopupReason,
    }
}

crate::abi_record! {
    /// A wheel movement and the pointer at which it occurred.
    pub struct UiActionWheel {
        /// Pointer at the wheel event target.
        pub facts: UiPointerFacts,
        /// Horizontal delta, positive toward the right.
        pub delta_x: f32,
        /// Vertical delta, positive toward the bottom.
        pub delta_y: f32,
        /// Unit of both deltas.
        pub delta_mode: UiWheelDeltaMode,
        /// Must be zero.
        pub reserved: UiReserved32,
    }
}

crate::abi_union! {
    /// Everything one semantic action reports beyond its envelope.
    pub struct UiActionPayload {
        /// Which payload a [`UiActionPayload`] carries.
        kind: UiActionPayloadKind,
        /// Decoded payload of a [`UiActionPayload`].
        data: UiActionPayloadData,
        payload: AbiPayload8<120>,
        variants {
            /// Nothing beyond the envelope.
            None = 0,
            /// Mount and unmount state.
            Mount = 1 (mount: UiActionMount),
            /// Pointer facts. A pan's start, end, and cancel carry zero delta.
            Pointer = 2 (facts: UiPointerFacts),
            /// Wheel or trackpad movement.
            Scroll = 3 (scroll: UiActionScroll),
            /// Pinch state.
            Pinch = 4 (pinch: UiActionPinch),
            /// The element focus moved to or from.
            Focus = 5 (related: UiOptionElementId),
            /// The new value of the property the envelope's subject names.
            Value = 6 (value: UiValue),
            /// A semantic command and its argument.
            Command = 7 (command: UiActionCommand),
            /// Drag and drop state.
            Drag = 8 (drag: UiActionDrag),
            /// A popup opening or closing.
            Popup = 9 (popup: UiActionPopup),
            /// Wheel deltas in their input units.
            Wheel = 10 (wheel: UiActionWheel),
        }
    }
}

const _: () = {
    assert!(core::mem::size_of::<UiActionPayload>() == 128);
    assert!(core::mem::align_of::<UiActionPayload>() == 8);
};
