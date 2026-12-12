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
        /// A three-dimensional ray pointer targeting world-space or XR UI.
        Ray = 3,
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

crate::abi_enum! {
    /// The shape a window's pointer takes.
    pub enum UiCursorIcon {
        /// The platform's default pointer.
        Default = 0,
        /// A pointing hand for links and interactive controls.
        Pointer = 1,
        /// An I-beam cursor for editable or selectable text.
        Text = 2,
        /// A precision crosshair.
        Crosshair = 3,
        /// Something that can be moved.
        Move = 4,
        /// Something that can be grabbed.
        Grab = 5,
        /// Something currently being grabbed.
        Grabbing = 6,
        /// An action that is not allowed here.
        NotAllowed = 7,
        /// The application is busy.
        Wait = 8,
        /// Work is in progress, while interaction continues.
        Progress = 9,
        /// Contextual help is available.
        Help = 10,
        /// Horizontal edge resize.
        EwResize = 11,
        /// Vertical edge resize.
        NsResize = 12,
        /// North-east / south-west diagonal resize.
        NeswResize = 13,
        /// North-west / south-east diagonal resize.
        NwseResize = 14,
        /// Column split resize.
        ColResize = 15,
        /// Row split resize.
        RowResize = 16,
        /// Hidden pointer.
        Hidden = 17,
    }
}

crate::abi_enum! {
    /// Unit of the horizontal and vertical wheel deltas.
    pub enum UiWheelDeltaMode {
        /// Logical pixels.
        Pixel = 0,
        /// Lines.
        Line = 1,
        /// Pages.
        Page = 2,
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

#[cfg(test)]
#[path = "tests/input/mod.rs"]
mod tests;
