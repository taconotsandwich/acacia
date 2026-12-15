//! The canonical typed property value. Every payload is structured data; no
//! surface exchanges CSS declaration text.
//!
//! One value type serves every property an element has: the style longhands a
//! stylesheet declares and the element state no stylesheet does. The kinds
//! only ever grow at the end, so a value written against an older table still
//! reads.

use acacia_core::{AssetId, Color};
use acacia_value::{Value, ValueShape};
use glam::{Vec2, Vec3, Vec4};
use uuid::Uuid;

use crate::abi::{AbiPayload8, UiBool, UiBool8};
use crate::arena::{UiSliceRef, UiStringRef, resolve_slice, resolve_str};
use crate::geometry::UiElementRect;
use crate::ids::{UiKeywordId, UiPropertyId};
use crate::value::{UiCollectionKey, UiValue, UiValueData};

use super::effect::{UiEase, UiFilterList, UiTransformList};
use super::paint::{UiClipPath, UiGradient, UiShadow};
use super::track::UiTrack;
use super::units::{UiAngle, UiDuration, UiLengthPercentage, UiPosition2};

crate::abi_record! {
    /// A span of an element's text.
    ///
    /// The offsets are UTF-8 byte positions in the element's text. `class`
    /// names what the span carries, such as the stylesheet class a run of
    /// source code is coloured by, and is empty for a span that carries
    /// nothing but its two ends, as a selection does.
    pub struct UiRange {
        /// Where the span starts.
        pub start: u32,
        /// Where the span ends.
        pub end: u32,
        /// The class the span carries; empty when it carries none.
        pub class: UiStringRef,
    }
}

crate::abi_union! {
    /// One canonical typed property value.
    ///
    /// A property descriptor declares exactly one accepted kind, or a closed
    /// union of kinds; nothing here is reparsed as a declaration.
    pub struct UiPropertyValue {
        /// Which payload a [`UiPropertyValue`] carries.
        kind: UiPropertyValueKind,
        /// Decoded payload of a [`UiPropertyValue`].
        data: UiPropertyValueData,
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
            TimingFunctionList = 17 (timings: UiSliceRef<UiEase>),
            /// An ordered property identifier list.
            PropertyIdList = 18 (properties: UiSliceRef<UiPropertyId>),
            /// An ordered animation name list.
            AnimationNameList = 19 (names: UiSliceRef<UiStringRef>),
            /// One collection key.
            CollectionKey = 20 (key: UiCollectionKey),
            /// An ordered list of collection keys.
            CollectionKeyList = 21 (keys: UiSliceRef<UiCollectionKey>),
            /// An element box.
            Rect = 22 (rect: UiElementRect),
            /// One span of text.
            Range = 23 (range: UiRange),
            /// An ordered list of text spans.
            RangeList = 24 (ranges: UiSliceRef<UiRange>),
            /// A 2-component float vector.
            Vec2 = 25 (value: [f32; 2]),
            /// A 3-component float vector.
            Vec3 = 26 (value: [f32; 3]),
            /// A 4-component float vector.
            Vec4 = 27 (value: [f32; 4]),
        }
    }
}

impl UiPropertyValue {
    /// The property value that says what the control and binding scalar
    /// `value` says, or `None` for the empty scalar, which no property value
    /// spells: a property with no value is cleared, not set to nothing.
    ///
    /// Arena references are carried as they are, so both values read from the
    /// same message.
    pub fn from_value(value: UiValue) -> Option<Self> {
        use UiPropertyValueData as P;
        let data = match value.data().ok()? {
            UiValueData::None => return None,
            UiValueData::Boolean(flag) => P::Boolean(UiBool::new(flag.get())),
            UiValueData::Integer(integer) => P::Integer(integer),
            UiValueData::Number(number) => P::Number(number),
            UiValueData::Text(text) => P::String(text),
            UiValueData::Color(color) => P::Color(color),
            UiValueData::AssetId(asset) => P::AssetId(asset),
            UiValueData::CollectionKey(key) => P::CollectionKey(key),
            UiValueData::CollectionKeys(keys) => P::CollectionKeyList(keys),
            UiValueData::Vec2(v) => P::Vec2(v),
            UiValueData::Vec3(v) => P::Vec3(v),
            UiValueData::Vec4(v) => P::Vec4(v),
        };
        Some(Self::new(data))
    }

    /// The control and binding scalar that says what this value says, or
    /// `None` when its kind is one no scalar carries.
    pub fn to_value(&self) -> Option<UiValue> {
        use UiPropertyValueData as P;
        let data = match self.data().ok()? {
            P::Boolean(flag) => UiValueData::Boolean(UiBool8::new(flag.get())),
            P::Integer(integer) => UiValueData::Integer(integer),
            P::Number(number) => UiValueData::Number(number),
            P::String(text) => UiValueData::Text(text),
            P::Color(color) => UiValueData::Color(color),
            P::AssetId(asset) => UiValueData::AssetId(asset),
            P::CollectionKey(key) => UiValueData::CollectionKey(key),
            P::CollectionKeyList(keys) => UiValueData::CollectionKeys(keys),
            P::Vec2(v) => UiValueData::Vec2(v),
            P::Vec3(v) => UiValueData::Vec3(v),
            P::Vec4(v) => UiValueData::Vec4(v),
            _ => return None,
        };
        Some(UiValue::new(data))
    }

    /// Canonical `acacia-value` shape this property value projects onto, when one exists.
    pub fn value_shape(&self) -> Option<ValueShape> {
        match self.data().ok()? {
            UiPropertyValueData::LengthPercentage(length) => length.to_value_length().map(|_| ValueShape::Length),
            UiPropertyValueData::CollectionKey(key) => Some(key.value_shape()),
            _ => self.kind().value_shape(),
        }
    }

    /// Project this property value into the closed canonical [`Value`] set using `arena`.
    ///
    /// UI-specific CSS compound payloads (`Position2`, `Gradient`, `ClipPath`, `Rect`, `Range`,
    /// transform/shadow/filter/track/timing lists) and relative CSS lengths return `None`.
    pub fn to_canonical_value(&self, arena: &[u8]) -> Option<Value> {
        use UiPropertyValueData as P;
        match self.data().ok()? {
            P::Keyword(keyword) => Some(Value::Id(u64::from(keyword.value()))),
            P::Boolean(flag) => Some(Value::Bool(flag.get())),
            P::Integer(integer) => Some(Value::Int(integer)),
            P::Number(number) => Some(Value::Float(number)),
            P::LengthPercentage(length) => length.to_value_length().map(Value::Length),
            P::Angle(angle) => Some(Value::from_f32(angle.radians)),
            P::Duration(duration) => Some(Value::from_f32(duration.seconds)),
            P::Color([r, g, b, a]) => Some(Value::Color(Color::new(r, g, b, a))),
            P::AssetId(bytes) => Some(Value::Asset(AssetId::from_uuid(Uuid::from_bytes(bytes)))),
            P::String(text) => resolve_str(arena, text).map(|s| Value::String(s.to_owned())),
            P::PropertyIdList(ids) => resolve_slice(arena, ids)
                .map(|items| Value::List(items.into_iter().map(|id| Value::Id(u64::from(id.value()))).collect())),
            P::AnimationNameList(names) => resolve_slice(arena, names)?
                .into_iter()
                .map(|name| resolve_str(arena, name).map(|s| Value::String(s.to_owned())))
                .collect::<Option<Vec<_>>>()
                .map(Value::List),
            P::CollectionKey(key) => key.to_canonical_value(arena),
            P::CollectionKeyList(keys) => resolve_slice(arena, keys)?
                .into_iter()
                .map(|key| key.to_canonical_value(arena))
                .collect::<Option<Vec<_>>>()
                .map(Value::List),
            P::Vec2(v) => Some(Value::Vec2(Vec2::from_array(v))),
            P::Vec3(v) => Some(Value::Vec3(Vec3::from_array(v))),
            P::Vec4(v) => Some(Value::Vec4(Vec4::from_array(v))),
            P::Position2(_)
            | P::TrackList(_)
            | P::TransformList(_)
            | P::ShadowList(_)
            | P::Gradient(_)
            | P::ClipPath(_)
            | P::FilterList(_)
            | P::TimingFunctionList(_)
            | P::Rect(_)
            | P::Range(_)
            | P::RangeList(_) => None,
        }
    }
}

impl UiPropertyValueKind {
    /// Canonical `acacia-value` shape when one fixed shape covers this kind.
    pub const fn value_shape(self) -> Option<ValueShape> {
        match self {
            Self::Keyword => Some(ValueShape::Id),
            Self::Boolean => Some(ValueShape::Bool),
            Self::Integer => Some(ValueShape::Int),
            Self::Number | Self::Angle | Self::Duration => Some(ValueShape::Float),
            Self::Color => Some(ValueShape::Color),
            Self::AssetId => Some(ValueShape::Asset),
            Self::String => Some(ValueShape::String),
            Self::Vec2 => Some(ValueShape::Vec2),
            Self::Vec3 => Some(ValueShape::Vec3),
            Self::Vec4 => Some(ValueShape::Vec4),
            Self::PropertyIdList | Self::AnimationNameList | Self::CollectionKeyList => Some(ValueShape::List),
            Self::LengthPercentage
            | Self::Position2
            | Self::TrackList
            | Self::TransformList
            | Self::ShadowList
            | Self::Gradient
            | Self::ClipPath
            | Self::FilterList
            | Self::TimingFunctionList
            | Self::CollectionKey
            | Self::Rect
            | Self::Range
            | Self::RangeList => None,
        }
    }
}

const _: () = {
    assert!(core::mem::size_of::<UiPropertyValue>() == 112);
    assert!(core::mem::align_of::<UiPropertyValue>() == 8);
};
