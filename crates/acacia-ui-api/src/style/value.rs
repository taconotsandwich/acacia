//! The canonical typed style value. Every payload is structured data; no
//! surface exchanges CSS declaration text.

use crate::abi::{AbiPayload8, UiBool};
use crate::arena::{UiSliceRef, UiStringRef};
use crate::ids::{UiKeywordId, UiPropertyId};

use super::effect::{UiFilterList, UiTimingFunction, UiTransformList};
use super::paint::{UiClipPath, UiGradient, UiShadow};
use super::track::UiTrack;
use super::units::{UiAngle, UiDuration, UiLengthPercentage, UiPosition2};

crate::abi_union! {
    /// One canonical typed style value.
    ///
    /// A property descriptor declares exactly one accepted kind, or a closed
    /// union of kinds; nothing here is reparsed as a declaration.
    pub struct UiStyleValue {
        /// Which payload a [`UiStyleValue`] carries.
        kind: UiStyleValueKind,
        /// Decoded payload of a [`UiStyleValue`].
        data: UiStyleValueData,
        payload: AbiPayload8<104>,
        variants {
            /// A property-specific keyword from the checked property manifest.
            Keyword = 0 (keyword: UiKeywordId),
            /// A boolean.
            Boolean = 1 (value: UiBool),
            /// A signed 64-bit integer.
            Integer = 2 (value: i64),
            /// A finite double.
            Number = 3 (value: f64),
            /// A length or percentage.
            LengthPercentage = 4 (value: UiLengthPercentage),
            /// An angle in radians.
            Angle = 5 (value: UiAngle),
            /// A duration in seconds.
            Duration = 6 (value: UiDuration),
            /// Linear RGBA.
            Color = 7 (value: [f32; 4]),
            /// A 16-byte asset identifier.
            AssetId = 8 (value: [u8; 16]),
            /// A literal string, such as generated content.
            String = 9 (value: UiStringRef),
            /// A two-axis position.
            Position2 = 10 (value: UiPosition2),
            /// A flat grid track list.
            TrackList = 11 (tracks: UiSliceRef<UiTrack>),
            /// An ordered transform list.
            TransformList = 12 (transforms: UiTransformList),
            /// An ordered shadow list.
            ShadowList = 13 (shadows: UiSliceRef<UiShadow>),
            /// A gradient.
            Gradient = 14 (gradient: UiGradient),
            /// A clip shape.
            ClipPath = 15 (clip: UiClipPath),
            /// An ordered filter list.
            FilterList = 16 (filters: UiFilterList),
            /// An ordered easing curve list.
            TimingFunctionList = 17 (timings: UiSliceRef<UiTimingFunction>),
            /// An ordered property identifier list.
            PropertyIdList = 18 (properties: UiSliceRef<UiPropertyId>),
            /// An ordered animation name list.
            AnimationNameList = 19 (names: UiSliceRef<UiStringRef>),
        }
    }
}

const _: () = {
    assert!(core::mem::size_of::<UiStyleValue>() == 112);
    assert!(core::mem::align_of::<UiStyleValue>() == 8);
};
