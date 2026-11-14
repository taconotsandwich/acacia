//! Pointer facts and modifier state carried by semantic actions.

use crate::abi::UiUnitScalar;
use crate::ids::UiPointerId;

crate::abi_enum! {
    /// The kind of device behind a pointer.
    pub enum UiPointerType {
        /// An indirect device such as a mouse or trackpad.
        Mouse = 0,
        /// A direct touch contact.
        Touch = 1,
        /// A stylus or pen.
        Pen = 2,
    }
}

crate::abi_enum! {
    /// The button a pointer action names.
    pub enum UiPointerButton {
        /// No button, for moves and hovers.
        None = 0,
        /// The primary button.
        Primary = 1,
        /// The secondary button.
        Secondary = 2,
        /// The auxiliary (middle) button.
        Auxiliary = 3,
        /// The backward navigation button.
        Back = 4,
        /// The forward navigation button.
        Forward = 5,
    }
}

crate::abi_mask! {
    /// Which pointer buttons are held. `None` has no bit.
    pub struct UiPointerButtons(u32) {
        PRIMARY = 0x0000_0001,
        SECONDARY = 0x0000_0002,
        AUXILIARY = 0x0000_0004,
        BACK = 0x0000_0008,
        FORWARD = 0x0000_0010,
    }
}

crate::abi_mask! {
    /// Which modifier keys are held.
    pub struct UiActionModifiers(u32) {
        SHIFT = 0x0000_0001,
        CONTROL = 0x0000_0002,
        ALT = 0x0000_0004,
        META = 0x0000_0008,
    }
}

crate::abi_record! {
    /// Everything a pointer action reports about the pointer that caused it.
    ///
    /// Coordinates and deltas are logical window units.
    pub struct UiPointerFacts {
        /// Identity of the pointer.
        pub pointer: UiPointerId,
        /// Device kind behind the pointer.
        pub pointer_type: UiPointerType,
        /// Button this action names.
        pub button: UiPointerButton,
        /// Buttons held while this action occurred.
        pub buttons: UiPointerButtons,
        /// Horizontal position.
        pub window_x: f32,
        /// Vertical position.
        pub window_y: f32,
        /// Horizontal movement since the previous action.
        pub delta_x: f32,
        /// Vertical movement since the previous action.
        pub delta_y: f32,
        /// Contact pressure in the closed interval `[0, 1]`.
        pub pressure: UiUnitScalar,
        /// How many presses in quick succession this action is the latest of,
        /// counting itself: one for a single press, two for a double click.
        pub click_count: u32,
    }
}
