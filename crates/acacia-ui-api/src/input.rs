//! Pointer facts and modifier state carried by semantic actions.

use crate::ids::UIPointerId;

ui_enum! {
    /// The kind of device behind a pointer.
    #[derive(serde::Serialize, serde::Deserialize)]
    #[non_exhaustive]
    pub enum UIPointerType {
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

ui_enum! {
    /// The button a pointer action names.
    #[derive(serde::Serialize, serde::Deserialize)]
    #[non_exhaustive]
    pub enum UIPointerButton {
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

ui_mask! {
    /// Which pointer buttons are held. `None` has no bit.
    pub struct UIPointerButtons(u32) {
        PRIMARY = 0x0000_0001,
        SECONDARY = 0x0000_0002,
        AUXILIARY = 0x0000_0004,
        BACK = 0x0000_0008,
        FORWARD = 0x0000_0010,
    }
}

ui_mask! {
    /// Which modifier keys are held.
    pub struct UIActionModifiers(u32) {
        SHIFT = 0x0000_0001,
        CONTROL = 0x0000_0002,
        ALT = 0x0000_0004,
        META = 0x0000_0008,
    }
}

ui_enum! {
    /// The shape a window's pointer takes.
    #[derive(serde::Serialize, serde::Deserialize)]
    pub enum UICursorIcon {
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

ui_enum! {
    /// Unit of the horizontal and vertical wheel deltas.
    #[derive(serde::Serialize, serde::Deserialize)]
    #[non_exhaustive]
    pub enum UIWheelDeltaMode {
        /// Logical pixels.
        Pixel = 0,
        /// Lines.
        Line = 1,
        /// Pages.
        Page = 2,
    }
}

/// Everything a pointer action reports about the pointer that caused it.
///
/// Coordinates and deltas are logical window units.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct UIPointerFacts {
    /// Identity of the pointer.
    pub pointer: UIPointerId,
    /// Device kind behind the pointer.
    pub pointer_type: UIPointerType,
    /// Button this action names.
    pub button: UIPointerButton,
    /// Buttons held while this action occurred.
    pub buttons: UIPointerButtons,
    /// Horizontal position.
    pub window_x: f32,
    /// Vertical position.
    pub window_y: f32,
    /// Horizontal movement since the previous action.
    pub delta_x: f32,
    /// Vertical movement since the previous action.
    pub delta_y: f32,
    /// Contact pressure in the closed interval `[0, 1]`.
    pub pressure: f32,
    /// How many presses in quick succession this action is the latest of,
    /// counting itself: one for a single press, two for a double click.
    pub click_count: u32,
}

impl UIPointerFacts {
    /// Facts about `pointer` that hold no button and sit at the origin.
    pub const fn new(pointer: UIPointerId, pointer_type: UIPointerType) -> Self {
        Self {
            pointer,
            pointer_type,
            button: UIPointerButton::None,
            buttons: UIPointerButtons::NONE,
            window_x: 0.0,
            window_y: 0.0,
            delta_x: 0.0,
            delta_y: 0.0,
            pressure: 0.0,
            click_count: 0,
        }
    }

    /// Replaces [`Self::button`].
    pub fn with_button(mut self, button: UIPointerButton) -> Self {
        self.button = button;
        self
    }

    /// Replaces [`Self::buttons`].
    pub fn with_buttons(mut self, buttons: UIPointerButtons) -> Self {
        self.buttons = buttons;
        self
    }

    /// Replaces [`Self::window_x`].
    pub fn with_window_x(mut self, window_x: f32) -> Self {
        self.window_x = window_x;
        self
    }

    /// Replaces [`Self::window_y`].
    pub fn with_window_y(mut self, window_y: f32) -> Self {
        self.window_y = window_y;
        self
    }

    /// Replaces [`Self::delta_x`].
    pub fn with_delta_x(mut self, delta_x: f32) -> Self {
        self.delta_x = delta_x;
        self
    }

    /// Replaces [`Self::delta_y`].
    pub fn with_delta_y(mut self, delta_y: f32) -> Self {
        self.delta_y = delta_y;
        self
    }

    /// Replaces [`Self::pressure`].
    pub fn with_pressure(mut self, pressure: f32) -> Self {
        self.pressure = pressure;
        self
    }

    /// Replaces [`Self::click_count`].
    pub fn with_click_count(mut self, click_count: u32) -> Self {
        self.click_count = click_count;
        self
    }
}

#[cfg(test)]
#[path = "tests/input/mod.rs"]
mod tests;
