//! The closed payload union carried by every semantic action.

use crate::abi::{AbiError, AbiPayload8};
use crate::arena::{UiSliceRef, UiStringRef};
use crate::ids::{UiActionId, UiElementId};
use crate::input::UiPointerFacts;
use crate::navigation::{UiPopupCloseReason, UiPopupOpenReason};
use crate::option::{UiOptionElementId, UiOptionI64, UiOptionValue};
use crate::value::{UiCollectionKey, UiValue};

crate::abi_record! {
    /// Mount state carried by `Mounted` and `Unmounted`.
    pub struct UiActionMount {
        /// Mount generation the element entered or left.
        pub mounted_generation: u32,
    }
}

crate::abi_record! {
    /// Wheel or trackpad movement carried by `Scroll`.
    pub struct UiActionScroll {
        /// Horizontal movement in logical window units.
        pub delta_x: f32,
        /// Vertical movement in logical window units.
        pub delta_y: f32,
    }
}

crate::abi_record! {
    /// Pinch state carried by the pinch actions.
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
            return Err(AbiError::OutOfRange {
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
    /// Selection state carried by `SelectionChanged`.
    pub struct UiActionSelection {
        /// Selected index, when the control selects by position.
        pub selected_index: UiOptionI64,
        /// Selected keys, when the control selects by collection key.
        pub selected_keys: UiSliceRef<UiCollectionKey>,
    }
}

crate::abi_record! {
    /// Semantic command carried by `Submit`, `Cancel`, and `Command`.
    pub struct UiActionCommand {
        /// Authored action name identifier.
        pub action: UiActionId,
        /// Authored argument, when the action carries one.
        pub argument: UiOptionValue,
    }
}

crate::abi_record! {
    /// Drag state carried by every drag and drop action.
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
    /// Popup state carried by `PopupOpened`.
    pub struct UiActionPopupOpened {
        /// Popup that opened.
        pub popup: UiElementId,
        /// Why it opened.
        pub reason: UiPopupOpenReason,
    }
}

crate::abi_record! {
    /// Popup state carried by `PopupClosed`.
    pub struct UiActionPopupClosed {
        /// Popup that closed.
        pub popup: UiElementId,
        /// Why it closed.
        pub reason: UiPopupCloseReason,
    }
}

crate::abi_union! {
    /// Everything one semantic action reports beyond its envelope.
    pub struct UiActionPayload {
        /// Which payload a [`UiActionPayload`] carries.
        kind: UiActionPayloadKind,
        /// Decoded payload of a [`UiActionPayload`].
        data: UiActionPayloadData,
        payload: AbiPayload8<112>,
        variants {
            /// Mount and unmount state.
            Mount = 0 (mount: UiActionMount),
            /// Pointer facts.
            Pointer = 1 (facts: UiPointerFacts),
            /// Wheel or trackpad movement.
            Scroll = 2 (scroll: UiActionScroll),
            /// Pan facts. Start, end, and cancel carry zero delta.
            Pan = 3 (facts: UiPointerFacts),
            /// Pinch state.
            Pinch = 4 (pinch: UiActionPinch),
            /// The element focus moved to or from.
            Focus = 5 (related: UiOptionElementId),
            /// The control's new value.
            Value = 6 (value: UiValue),
            /// The control's new text.
            Text = 7 (text: UiStringRef),
            /// The control's new selection.
            Selection = 8 (selection: UiActionSelection),
            /// A semantic command and its argument.
            Command = 9 (command: UiActionCommand),
            /// Drag and drop state.
            Drag = 10 (drag: UiActionDrag),
            /// A popup opening.
            PopupOpened = 11 (opened: UiActionPopupOpened),
            /// A popup closing.
            PopupClosed = 12 (closed: UiActionPopupClosed),
        }
    }
}

const _: () = {
    assert!(core::mem::size_of::<UiActionPayload>() == 120);
    assert!(core::mem::align_of::<UiActionPayload>() == 8);
};
