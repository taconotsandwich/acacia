//! Language-neutral UI identities, values, DOM events, styling primitives,
//! authoring inventory, and motion ports.
//!
//! This crate owns no renderer, platform backend, or ECS document model: it
//! defines the shared pure-Rust UI vocabulary and the compact validating codecs
//! that cross the C ABI boundary between Rust and managed code.

#![forbid(unsafe_code)]

macro_rules! ui_id {
    (
        $(#[$meta:meta])*
        pub struct $name:ident($repr:ty);
    ) => {
        $(#[$meta])*
        #[repr(transparent)]
        #[derive(
            Clone,
            Copy,
            Debug,
            Default,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            serde::Serialize,
            serde::Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name($repr);

        impl $name {
            /// Sentinel zero identifier.
            pub const NONE: Self = Self(0);

            /// Construct an identifier from its raw number.
            pub const fn new(value: $repr) -> Self {
                Self(value)
            }

            /// Raw underlying identifier value.
            pub const fn value(self) -> $repr {
                self.0
            }

            /// Whether this identifier is the sentinel zero value.
            pub const fn is_none(self) -> bool {
                self.0 == 0
            }
        }
    };
}

macro_rules! ui_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $(
                $(#[$vmeta:meta])*
                $variant:ident = $value:literal,
            )+
        }
    ) => {
        $(#[$meta])*
        #[repr(u32)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $(
                $(#[$vmeta])*
                $variant = $value,
            )+
        }

        impl $name {
            /// Every declared variant in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// Decode a variant from its numeric discriminant.
            pub const fn from_u32(raw: u32) -> Option<Self> {
                match raw {
                    $($value => Some(Self::$variant),)+
                    _ => None,
                }
            }

            /// Numeric discriminant of this variant.
            pub const fn to_u32(self) -> u32 {
                self as u32
            }
        }
    };
}

macro_rules! ui_mask {
    (
        $(#[$meta:meta])*
        pub struct $name:ident(u32) {
            $(
                $flag:ident = $bits:literal,
            )+
        }
    ) => {
        $(#[$meta])*
        #[repr(transparent)]
        #[derive(
            Clone,
            Copy,
            Debug,
            Default,
            PartialEq,
            Eq,
            Hash,
            serde::Serialize,
            serde::Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(u32);

        impl $name {
            /// No flags set.
            pub const EMPTY: Self = Self(0);
            $(pub const $flag: Self = Self($bits);)+
            /// Every defined flag set.
            pub const ALL: Self = Self(0 $(| $bits)+);

            /// Construct from raw bits, rejecting undefined bits.
            pub const fn from_bits(bits: u32) -> Option<Self> {
                if bits & !Self::ALL.0 == 0 {
                    Some(Self(bits))
                } else {
                    None
                }
            }

            /// Raw bitmask storage.
            pub const fn bits(self) -> u32 {
                self.0
            }

            /// Whether no flag is set.
            pub const fn is_empty(self) -> bool {
                self.0 == 0
            }

            /// Whether every bit in `other` is set in `self`.
            pub const fn contains(self, other: Self) -> bool {
                (self.0 & other.0) == other.0
            }
        }

        impl core::ops::BitOr for $name {
            type Output = Self;

            fn bitor(self, rhs: Self) -> Self::Output {
                Self(self.0 | rhs.0)
            }
        }

        impl core::ops::BitOrAssign for $name {
            fn bitor_assign(&mut self, rhs: Self) {
                self.0 |= rhs.0;
            }
        }

        impl core::ops::BitAnd for $name {
            type Output = Self;

            fn bitand(self, rhs: Self) -> Self::Output {
                Self(self.0 & rhs.0)
            }
        }

        impl core::ops::BitAndAssign for $name {
            fn bitand_assign(&mut self, rhs: Self) {
                self.0 &= rhs.0;
            }
        }
    };
}

pub mod action;
pub mod authoring;
pub mod engine;
pub mod event_codec;
pub mod geometry;
pub mod ids;
pub mod input;
pub mod listener;
pub mod motion;
pub mod navigation;
mod property;
pub mod script;
pub mod style;
pub mod value;
pub mod value_codec;
pub mod web_event;

pub use action::{
    UI_EVENT_NAMES, UI_EVENT_TABLE, UIActionCommand, UIActionDrag, UIActionPayload, UIActionPayloadData,
    UIActionPayloadKind, UIActionPopup, UIActionScroll, UIActionWheel, UIDispatchPhase, UIEventId, UIEventKey,
    UIEventNameRow, UIEventPhase, UIEventRow, UIEventSet, dom_event_name, dom_event_pairs, is_dom_event_name,
};
pub use authoring::{
    UIAuthoringDigest, UIAuthoringEntry, UIAuthoringEntryId, UIAuthoringEntryKind, UIAuthoringFragment,
    UIAuthoringManifest, UIAuthoringMergeError, UIAuthoringObligation, UIAuthoringPackage, merge_authoring_fragments,
};
pub use geometry::{DomRect, UIElementRect, UIExtent, UIPresentationHit};
pub use ids::{
    UIActionId, UIBindingId, UICollectionFieldId, UICollectionId, UIDocumentInstanceId, UIKeywordId, UIListenerId,
    UIPointerId, UIPropertyId, UIStateId,
};
pub use input::{
    UIActionModifiers, UICursorIcon, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerType, UIWheelDeltaMode,
};
#[cfg(feature = "ecs")]
pub use listener::{UIDispatchOutcome, UIListener, UIListenerCall, UIListenerCallback};
pub use listener::{UIListenerHostKind, UIListenerOptions};
pub use navigation::{
    SELECTION_MODE_ATTRIBUTE, UIFocusDirection, UIPopupAlignment, UIPopupPlacement, UIPopupReason, UIPopupSide,
    UIScrollAlignment, UISelectionMode,
};
pub use property::{STATE_PROPERTIES, UIPropertyAccess, UIStateProperty};
pub use style::{
    UIAngle, UIBackgroundRepeatStyle, UIBlendMode, UICornerRadii, UIDuration, UIEdgeSizes, UIFillRule, UIImageSampler,
    UILengthPercentage, UILengthPercentageUnit, UIObjectFit, UIPosition2, UIPropertyValueKind, UIRadialGradientShape,
    UITextRange,
};
pub use value::{
    UIBindingWrite, UICollectionChange, UICollectionField, UICollectionKey, UICollectionKeyKind, UICollectionRecord,
    UICommandError, UIDrawKind, UIValue, UIValueKind,
};
pub use value_codec::UICodecError;
pub use web_event::{
    CommandEvent, DragEvent, FocusEvent, InputEvent, KeyboardEvent, PointerEvent, ToggleEvent, UIEvent, WheelEvent,
};
