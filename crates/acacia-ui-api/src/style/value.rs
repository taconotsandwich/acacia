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

use crate::abi::{AbiPayload8, UIBool, UIBool8};
use crate::arena::{UISliceRef, UIStringRef, resolve_slice, resolve_str};
use crate::geometry::UIElementRect;
use crate::ids::{UIKeywordId, UIPropertyId};
use crate::value::{UICollectionKey, UIValue, UIValueData};

use super::effect::{UIEase, UIFilterList, UITransformList};
use super::paint::{UIClipPath, UIGradient, UIShadow};
use super::track::UITrack;
use super::units::{UIAngle, UIDuration, UILengthPercentage, UIPosition2};

crate::abi_record! {
    /// A span of an element's text.
    ///
    /// The offsets are UTF-8 byte positions in the element's text. `class`
    /// names what the span carries, such as the stylesheet class a run of
    /// source code is coloured by, and is empty for a span that carries
    /// nothing but its two ends, as a selection does.
    pub struct UITextRange {
        /// Where the span starts.
        pub start: u32,
        /// Where the span ends.
        pub end: u32,
        /// The class the span carries; empty when it carries none.
        pub class: UIStringRef,
    }
}

crate::abi_union! {
    /// One canonical typed property value.
    ///
    /// A property descriptor declares exactly one accepted kind, or a closed
    /// union of kinds; nothing here is reparsed as a declaration.
    pub struct UIPropertyValue {
        /// Which payload a [`UIPropertyValue`] carries.
        kind: UIPropertyValueKind,
        /// Decoded payload of a [`UIPropertyValue`].
        data: UIPropertyValueData,
        payload: AbiPayload8<104>,
        variants {
            /// A property-specific keyword from the checked property manifest.
            Keyword = 0 (keyword: UIKeywordId),
            /// A boolean.
            Boolean = 1 (value: UIBool),
            /// A signed 64-bit integer.
            Integer = 2 (value: i64),
            /// A finite double.
            Number = 3 (value: f64),
            /// A length or percentage.
            LengthPercentage = 4 (value: UILengthPercentage),
            /// An angle in radians.
            Angle = 5 (value: UIAngle),
            /// A duration in seconds.
            Duration = 6 (value: UIDuration),
            /// Linear RGBA.
            Color = 7 (value: [f32; 4]),
            /// A 16-byte asset identifier.
            AssetId = 8 (value: [u8; 16]),
            /// A literal string, such as generated content.
            String = 9 (value: UIStringRef),
            /// A two-axis position.
            Position2 = 10 (value: UIPosition2),
            /// A flat grid track list.
            TrackList = 11 (tracks: UISliceRef<UITrack>),
            /// An ordered transform list.
            TransformList = 12 (transforms: UITransformList),
            /// An ordered shadow list.
            ShadowList = 13 (shadows: UISliceRef<UIShadow>),
            /// A gradient.
            Gradient = 14 (gradient: UIGradient),
            /// A clip shape.
            ClipPath = 15 (clip: UIClipPath),
            /// An ordered filter list.
            FilterList = 16 (filters: UIFilterList),
            /// An ordered easing curve list.
            TimingFunctionList = 17 (timings: UISliceRef<UIEase>),
            /// An ordered property identifier list.
            PropertyIdList = 18 (properties: UISliceRef<UIPropertyId>),
            /// An ordered animation name list.
            AnimationNameList = 19 (names: UISliceRef<UIStringRef>),
            /// One collection key.
            CollectionKey = 20 (key: UICollectionKey),
            /// An ordered list of collection keys.
            CollectionKeyList = 21 (keys: UISliceRef<UICollectionKey>),
            /// An element box.
            Rect = 22 (rect: UIElementRect),
            /// One span of text.
            Range = 23 (range: UITextRange),
            /// An ordered list of text spans.
            RangeList = 24 (ranges: UISliceRef<UITextRange>),
            /// A 2-component float vector.
            Vec2 = 25 (value: [f32; 2]),
            /// A 3-component float vector.
            Vec3 = 26 (value: [f32; 3]),
            /// A 4-component float vector.
            Vec4 = 27 (value: [f32; 4]),
        }
    }
}

impl UIPropertyValue {
    /// The property value that says what the control and binding scalar
    /// `value` says, or `None` for the empty scalar, which no property value
    /// spells: a property with no value is cleared, not set to nothing.
    ///
    /// Arena references are carried as they are, so both values read from the
    /// same message.
    pub fn from_value(value: UIValue) -> Option<Self> {
        use UIPropertyValueData as P;
        let data = match value.data().ok()? {
            UIValueData::None => return None,
            UIValueData::Boolean(flag) => P::Boolean(UIBool::new(flag.get())),
            UIValueData::Integer(integer) => P::Integer(integer),
            UIValueData::Number(number) => P::Number(number),
            UIValueData::Text(text) => P::String(text),
            UIValueData::Color(color) => P::Color(color),
            UIValueData::AssetId(asset) => P::AssetId(asset),
            UIValueData::CollectionKey(key) => P::CollectionKey(key),
            UIValueData::CollectionKeys(keys) => P::CollectionKeyList(keys),
            UIValueData::Vec2(v) => P::Vec2(v),
            UIValueData::Vec3(v) => P::Vec3(v),
            UIValueData::Vec4(v) => P::Vec4(v),
        };
        Some(Self::new(data))
    }

    /// The control and binding scalar that says what this value says, or
    /// `None` when its kind is one no scalar carries.
    pub fn to_value(&self) -> Option<UIValue> {
        use UIPropertyValueData as P;
        let data = match self.data().ok()? {
            P::Boolean(flag) => UIValueData::Boolean(UIBool8::new(flag.get())),
            P::Integer(integer) => UIValueData::Integer(integer),
            P::Number(number) => UIValueData::Number(number),
            P::String(text) => UIValueData::Text(text),
            P::Color(color) => UIValueData::Color(color),
            P::AssetId(asset) => UIValueData::AssetId(asset),
            P::CollectionKey(key) => UIValueData::CollectionKey(key),
            P::CollectionKeyList(keys) => UIValueData::CollectionKeys(keys),
            P::Vec2(v) => UIValueData::Vec2(v),
            P::Vec3(v) => UIValueData::Vec3(v),
            P::Vec4(v) => UIValueData::Vec4(v),
            _ => return None,
        };
        Some(UIValue::new(data))
    }

    /// Canonical `acacia-value` shape this property value projects onto, when one exists.
    pub fn value_shape(&self) -> Option<ValueShape> {
        match self.data().ok()? {
            UIPropertyValueData::LengthPercentage(length) => length.to_value_length().map(|_| ValueShape::Length),
            UIPropertyValueData::CollectionKey(key) => Some(key.value_shape()),
            _ => self.kind().value_shape(),
        }
    }

    /// Project this property value into the closed canonical [`Value`] set using `arena`.
    ///
    /// UI-specific CSS compound payloads (`Position2`, `Gradient`, `ClipPath`, `Rect`, `Range`,
    /// transform/shadow/filter/track/timing lists) and relative CSS lengths return `None`.
    pub fn to_canonical_value(&self, arena: &[u8]) -> Option<Value> {
        use UIPropertyValueData as P;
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

impl UIPropertyValueKind {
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
    assert!(core::mem::size_of::<UIPropertyValue>() == 112);
    assert!(core::mem::align_of::<UIPropertyValue>() == 8);
};
