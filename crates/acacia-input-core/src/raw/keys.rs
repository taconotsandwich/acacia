//! The physical keys a keyboard reports, by their W3C `KeyboardEvent.code`
//! names. `Keyboard/KeyW` is the key a US layout prints W on, wherever the
//! active layout puts W.

use core::fmt;
use serde::{Deserialize, Serialize};

macro_rules! define_keys {
    ($($variant:ident),+ $(,)?) => {
        /// A physical key, named by its W3C `KeyboardEvent.code`, in the order
        /// of winit's `KeyCode`. The C# `Key` enum has the same numbers.
        #[repr(u8)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[non_exhaustive]
        pub enum Key {
            /// No key: what an unset binding holds. It is never down.
            #[default]
            None = 0,
            $($variant,)+
        }

        impl Key {
            /// Every key a keyboard can have, [`Self::None`] left out, in the
            /// order of their numbers.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// W3C `KeyboardEvent.code` name for this key; empty for
            /// [`Self::None`].
            pub const fn code(self) -> &'static str {
                match self {
                    Self::None => "",
                    _ => KEY_NAMES[self as usize - 1],
                }
            }

            /// The key's control path, such as `Keyboard/KeyW`; empty for
            /// [`Self::None`].
            pub const fn path(self) -> &'static str {
                match self {
                    Self::None => "",
                    _ => KEY_PATHS[self as usize - 1],
                }
            }

            /// Look up a key by its W3C `KeyboardEvent.code` name. No name
            /// finds [`Self::None`].
            pub fn from_code(code: &str) -> Option<Self> {
                match code {
                    $(stringify!($variant) => Some(Self::$variant),)+
                    _ => None,
                }
            }

            /// Look up a key by its number, 0 for [`Self::None`].
            pub const fn from_index(index: usize) -> Option<Self> {
                match index {
                    0 => Some(Self::None),
                    _ if index <= Self::ALL.len() => Some(Self::ALL[index - 1]),
                    _ => None,
                }
            }
        }

        /// The name of every key in [`Key::ALL`], in its order, which is winit's
        /// `KeyCode`'s.
        pub const KEY_NAMES: [&str; Key::ALL.len()] = [$(stringify!($variant),)+];

        /// The control path of every key, in the order of [`KEY_NAMES`].
        pub const KEY_PATHS: [&str; Key::ALL.len()] = [$(concat!("Keyboard/", stringify!($variant)),)+];
    };
}

define_keys!(
    Backquote,
    Backslash,
    BracketLeft,
    BracketRight,
    Comma,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Equal,
    IntlBackslash,
    IntlRo,
    IntlYen,
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    Minus,
    Period,
    Quote,
    Semicolon,
    Slash,
    AltLeft,
    AltRight,
    Backspace,
    CapsLock,
    ContextMenu,
    ControlLeft,
    ControlRight,
    Enter,
    MetaLeft,
    MetaRight,
    ShiftLeft,
    ShiftRight,
    Space,
    Tab,
    Convert,
    KanaMode,
    Lang1,
    Lang2,
    Lang3,
    Lang4,
    Lang5,
    NonConvert,
    Delete,
    End,
    Help,
    Home,
    Insert,
    PageDown,
    PageUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    NumLock,
    Numpad0,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Numpad7,
    Numpad8,
    Numpad9,
    NumpadAdd,
    NumpadBackspace,
    NumpadClear,
    NumpadClearEntry,
    NumpadComma,
    NumpadDecimal,
    NumpadDivide,
    NumpadEnter,
    NumpadEqual,
    NumpadHash,
    NumpadMemoryAdd,
    NumpadMemoryClear,
    NumpadMemoryRecall,
    NumpadMemoryStore,
    NumpadMemorySubtract,
    NumpadMultiply,
    NumpadParenLeft,
    NumpadParenRight,
    NumpadStar,
    NumpadSubtract,
    Escape,
    Fn,
    FnLock,
    PrintScreen,
    ScrollLock,
    Pause,
    BrowserBack,
    BrowserFavorites,
    BrowserForward,
    BrowserHome,
    BrowserRefresh,
    BrowserSearch,
    BrowserStop,
    Eject,
    LaunchApp1,
    LaunchApp2,
    LaunchMail,
    MediaPlayPause,
    MediaSelect,
    MediaStop,
    MediaTrackNext,
    MediaTrackPrevious,
    Power,
    Sleep,
    AudioVolumeDown,
    AudioVolumeMute,
    AudioVolumeUp,
    WakeUp,
    Super,
    Hyper,
    Turbo,
    Abort,
    Resume,
    Suspend,
    Again,
    Copy,
    Cut,
    Find,
    Open,
    Paste,
    Props,
    Select,
    Undo,
    Hiragana,
    Katakana,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    F13,
    F14,
    F15,
    F16,
    F17,
    F18,
    F19,
    F20,
    F21,
    F22,
    F23,
    F24,
    F25,
    F26,
    F27,
    F28,
    F29,
    F30,
    F31,
    F32,
    F33,
    F34,
    F35,
);

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

#[cfg(test)]
#[path = "../tests/raw/keys.rs"]
mod tests;
