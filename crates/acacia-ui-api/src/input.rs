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

#[cfg(feature = "window")]
mod window_conversions {
    use super::{UiCursorIcon, UiPointerButton, UiPointerButtons, UiPointerType};
    use acacia_window::{CursorIcon, PointerButton, PointerButtons, PointerKind};

    macro_rules! bidirectional_enum {
        ($window:ty, $abi:ty, [$( $window_variant:ident => $abi_variant:ident ),+ $(,)?]) => {
            impl From<$window> for $abi {
                fn from(value: $window) -> Self {
                    match value {
                        $( <$window>::$window_variant => <$abi>::$abi_variant, )+
                    }
                }
            }

            impl From<$abi> for $window {
                fn from(value: $abi) -> Self {
                    match value {
                        $( <$abi>::$abi_variant => <$window>::$window_variant, )+
                    }
                }
            }
        };
    }

    bidirectional_enum!(PointerKind, UiPointerType, [
        Mouse => Mouse,
        Touch => Touch,
        Pen => Pen,
    ]);

    bidirectional_enum!(CursorIcon, UiCursorIcon, [
        Default => Default,
        Pointer => Pointer,
        Text => Text,
        Crosshair => Crosshair,
        Move => Move,
        Grab => Grab,
        Grabbing => Grabbing,
        NotAllowed => NotAllowed,
        Wait => Wait,
        Progress => Progress,
        Help => Help,
        EwResize => EwResize,
        NsResize => NsResize,
        NeswResize => NeswResize,
        NwseResize => NwseResize,
        ColResize => ColResize,
        RowResize => RowResize,
        Hidden => Hidden,
    ]);

    const BUTTON_PAIRS: [(PointerButton, UiPointerButton, UiPointerButtons); 5] = [
        (PointerButton::Left, UiPointerButton::Primary, UiPointerButtons::PRIMARY),
        (
            PointerButton::Right,
            UiPointerButton::Secondary,
            UiPointerButtons::SECONDARY,
        ),
        (
            PointerButton::Middle,
            UiPointerButton::Auxiliary,
            UiPointerButtons::AUXILIARY,
        ),
        (PointerButton::Back, UiPointerButton::Back, UiPointerButtons::BACK),
        (
            PointerButton::Forward,
            UiPointerButton::Forward,
            UiPointerButtons::FORWARD,
        ),
    ];

    impl From<PointerButton> for UiPointerButton {
        fn from(button: PointerButton) -> Self {
            BUTTON_PAIRS
                .iter()
                .find_map(|&(window, abi, _)| (window == button).then_some(abi))
                .unwrap_or(Self::None)
        }
    }

    impl TryFrom<UiPointerButton> for PointerButton {
        type Error = ();

        fn try_from(button: UiPointerButton) -> Result<Self, Self::Error> {
            BUTTON_PAIRS
                .iter()
                .find_map(|&(window, abi, _)| (abi == button).then_some(window))
                .ok_or(())
        }
    }

    impl From<PointerButtons> for UiPointerButtons {
        fn from(buttons: PointerButtons) -> Self {
            let mut out = Self::EMPTY;
            for &(window, _, abi_mask) in &BUTTON_PAIRS {
                if buttons.contains(window) {
                    out = out.with(abi_mask);
                }
            }
            out
        }
    }

    impl From<UiPointerButtons> for PointerButtons {
        fn from(buttons: UiPointerButtons) -> Self {
            let mut out = Self::EMPTY;
            for &(window, _, abi_mask) in &BUTTON_PAIRS {
                if buttons.contains(abi_mask) {
                    out.insert(window);
                }
            }
            out
        }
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
