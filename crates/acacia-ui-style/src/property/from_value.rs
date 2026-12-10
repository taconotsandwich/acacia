//! Building a declaration from a canonical typed value.
//!
//! The presentation surface writes a longhand by naming it and handing over a
//! [`UiPropertyValue`], never a CSS string. This is where that value becomes the
//! same [`CssProperty`] the parser would have produced, without a parser: a
//! registry row states which payload kinds it takes and which keywords it
//! accepts, and the conversion below states what each payload means for the
//! type that row stores.
//!
//! Two rules keep the typed path and the authored path from drifting apart.
//! A payload is accepted exactly where the row's own grammar would have
//! accepted the equivalent authored value -- lengths in `px` and `%` because
//! those are the only units the cascade stores, numbers where a number parses
//! -- so nothing is writable at runtime that an author could not have written.
//! And a keyword's membership is settled by the row, not here: this file says
//! what `auto` means for a size, while [`super::registry::UiPropertyDescriptor::accepts_keyword`]
//! says whether the property accepts it at all.

use acacia_core::Color;
use acacia_ui_api::{
    UiKeywordId, UiLengthPercentage, UiLengthPercentageUnit, UiPosition2, UiPropertyValue, UiPropertyValueData,
};

use super::*;
use crate::transform::{Perspective, Scale, TransformList, TransformOrigin, Translate};

mod compound;

/// A canonical typed value with its arena references resolved.
///
/// A [`UiPropertyValue`] carrying a string names bytes in the message that
/// carried it, so the value alone is not enough to read one. Resolving once,
/// here, is what lets every conversion below be a plain match: a kind the
/// style engine stores no declaration for never reaches them.
pub(crate) enum TypedValue<'a> {
    /// A keyword, identified by spelling.
    Keyword(UiKeywordId),
    /// A signed integer.
    Integer(i64),
    /// A finite number.
    Number(f64),
    /// A length or percentage in one explicit unit.
    Length(UiLengthPercentage),
    /// Linear RGBA.
    Color([f32; 4]),
    /// A two-axis position.
    Position(UiPosition2),
    /// A 16-byte asset identifier.
    Asset(acacia_core::AssetId),
    /// A string read out of the owning arena.
    Text(&'a str),
    Angle(crate::dimension::Angle),
    Duration(f32),
    Tracks(Vec<TrackComponent>),
    Transforms(TransformList),
    Filters(FilterList),
    Timings(Vec<acacia_curve::Ease>),
    Properties(Vec<crate::transition::TransitionTarget>),
    AnimationNames(Vec<Option<String>>),
    Shadows(Vec<BoxShadow>),
    Gradient(Gradient),
    Clip(ClipPath),
}

impl<'a> TypedValue<'a> {
    /// Resolve `value` against the arena that carried it.
    ///
    /// Returns `None` for a malformed value, for a string that does not lie
    /// inside `arena` as UTF-8, and for every payload kind the cascade has no
    /// declaration for; a caller reports all three the same way, because in
    /// each case there is no declaration to write.
    pub(crate) fn resolve(value: &UiPropertyValue, arena: &'a [u8]) -> Option<Self> {
        match value.data().ok()? {
            UiPropertyValueData::Keyword(keyword) => Some(Self::Keyword(keyword)),
            UiPropertyValueData::Integer(value) => Some(Self::Integer(value)),
            UiPropertyValueData::Number(value) => value.is_finite().then_some(Self::Number(value)),
            UiPropertyValueData::LengthPercentage(value) => value.value.is_finite().then_some(Self::Length(value)),
            UiPropertyValueData::Color(value) => value.iter().all(|c| c.is_finite()).then_some(Self::Color(value)),
            UiPropertyValueData::AssetId(bytes) => Some(Self::Asset(acacia_core::AssetId::from_uuid(
                uuid::Uuid::from_bytes(bytes),
            ))),
            UiPropertyValueData::Position2(value) => Some(Self::Position(value)),
            UiPropertyValueData::String(reference) => {
                let start = reference.offset as usize;
                let end = start.checked_add(reference.byte_len as usize)?;
                let bytes = arena.get(start..end)?;
                Some(Self::Text(core::str::from_utf8(bytes).ok()?))
            }
            data => compound::resolve(data, arena),
        }
    }

    /// Whether this value is the keyword spelled `spelling`.
    pub(crate) fn is_keyword(&self, spelling: &str) -> bool {
        matches!(self, Self::Keyword(id) if *id == UiKeywordId::from_spelling(spelling))
    }

    /// This value as a length the cascade can store.
    ///
    /// Only `px` and `%` survive: the cascade stores a resolved length, and
    /// the font size and viewport a font- or viewport-relative unit would need
    /// belong to an element being styled, not to a declaration.
    fn length(&self) -> Option<LengthPercentage> {
        let Self::Length(length) = self else {
            return None;
        };
        match length.unit {
            UiLengthPercentageUnit::Px => Some(LengthPercentage::Px(length.value)),
            UiLengthPercentageUnit::Percent => Some(LengthPercentage::Percent(length.value)),
            _ => None,
        }
    }

    /// This value as a pixel length, for a property that stores no percentage.
    pub(crate) fn pixels(&self) -> Option<f32> {
        match self.length()? {
            LengthPercentage::Px(value) => Some(value),
            LengthPercentage::Percent(_) | LengthPercentage::Calc(_) => None,
        }
    }

    /// This value as a finite number.
    fn number(&self) -> Option<f32> {
        match self {
            Self::Number(value) => (*value as f32).is_finite().then_some(*value as f32),
            _ => None,
        }
    }

    /// This value as a signed 32-bit integer.
    fn integer(&self) -> Option<i32> {
        match self {
            Self::Integer(value) => i32::try_from(*value).ok(),
            _ => None,
        }
    }

    /// This value as a colour.
    fn color(&self) -> Option<Color> {
        match self {
            Self::Color([r, g, b, a]) => Some(Color {
                r: *r,
                g: *g,
                b: *b,
                a: *a,
            }),
            _ => None,
        }
    }

    /// This value as a string.
    fn text(&self) -> Option<&'a str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// Builds one longhand's declaration payload from a canonical typed value.
///
/// Implemented for the type each registry row stores, so the row itself needs
/// to say nothing: its grammar names the `CssProperty` variant, and the
/// variant's payload type selects the conversion.
pub(crate) trait FromStyleValue: Sized {
    /// This payload from `value`, or `None` when the value is not one this
    /// payload takes.
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self>;

    /// Write `value` into this payload's own storage. Only a payload that owns
    /// heap storage it can keep has this form; every other payload is rebuilt.
    fn write_typed_value(&mut self, _value: &TypedValue<'_>) -> WrittenInPlace {
        WrittenInPlace::Rebuild
    }
}

/// What writing a typed value into a payload's own storage did.
pub(crate) enum WrittenInPlace {
    /// The payload holds the value now; `true` when that changed it.
    Written(bool),
    /// The value is not one this payload takes, and the payload is unchanged.
    Refused,
    /// The payload has no in-place form, so a new one has to be built.
    Rebuild,
}

/// Make `layers` the one layer `layer`, keeping the list's storage, and say
/// whether that changed it.
pub(crate) fn write_one_layer<T: PartialEq>(layers: &mut Vec<T>, layer: T) -> bool {
    if let [only] = layers.as_slice()
        && *only == layer
    {
        return false;
    }
    layers.clear();
    layers.push(layer);
    true
}

// Payloads without a canonical ABI representation.
macro_rules! no_typed_form {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl FromStyleValue for $ty {
                fn from_typed_value(_value: &TypedValue<'_>) -> Option<Self> {
                    None
                }
            }
        )+
    };
}

no_typed_form!(
    GridLine,
    GridEdge,
    GridTemplateAreas,
    TextFit,
    BackgroundSize,
    BackgroundRepeat,
    Vec<BackgroundSize>,
    Vec<BackgroundRepeat>,
    ScrollbarColors,
    ScrollSnapType,
    ScrollSnapAlign,
    Sides<BorderImageWidthValue>,
    Vec<IterationCount>,
    Vec<PlaybackDirection>,
    Vec<FillMode>,
    Vec<PlayState>,
);

impl FromStyleValue for LengthPercentage {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        value.length()
    }
}

impl FromStyleValue for CornerRadius {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        LengthPercentage::from_typed_value(value).map(Self::circular)
    }
}

impl FromStyleValue for LengthPercentageAuto {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("auto") {
            return Some(Self::Auto);
        }
        if value.is_keyword("none") {
            return Some(Self::None);
        }
        if value.is_keyword("min-content") {
            return Some(Self::MinContent);
        }
        if value.is_keyword("max-content") {
            return Some(Self::MaxContent);
        }
        if value.is_keyword("fit-content") {
            return Some(Self::FitContent);
        }
        if value.is_keyword("content") {
            return Some(Self::Content);
        }
        match value.length()? {
            LengthPercentage::Px(value) => Some(Self::Px(value)),
            LengthPercentage::Percent(value) => Some(Self::Percent(value)),
            LengthPercentage::Calc(id) => Some(Self::Calc(id)),
        }
    }
}

impl FromStyleValue for Color {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        value.color()
    }
}

impl FromStyleValue for f32 {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        value.number()
    }
}

impl FromStyleValue for i32 {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        value.integer()
    }
}

impl FromStyleValue for u16 {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        let weight = value.number()?;
        (1.0..=1000.0).contains(&weight).then_some(weight as u16)
    }
}

impl FromStyleValue for Option<f32> {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("auto") {
            return Some(None);
        }
        let ratio = value.number()?;
        (ratio >= 0.0).then_some(Some(ratio))
    }
}

impl FromStyleValue for String {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        Some(value.text()?.to_owned())
    }
}

impl FromStyleValue for Option<String> {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("none") {
            return Some(None);
        }
        Some(Some(value.text()?.to_owned()))
    }
}

impl FromStyleValue for ZIndex {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("auto") {
            return Some(Self::Auto);
        }
        Some(Self::Integer(value.integer()?))
    }
}

/// A typed write names a shape; a picture is only ever authored, because no
/// payload kind carries its url, hotspot and fallback together.
impl FromStyleValue for Cursor {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        Self::KEYWORDS
            .into_iter()
            .find(|(spelling, _)| value.is_keyword(spelling))
            .map(|(_, shape)| shape)
    }
}

impl FromStyleValue for Overflow {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("visible") => Some(Self::Visible),
            _ if value.is_keyword("hidden") => Some(Self::Hidden),
            _ if value.is_keyword("clip") => Some(Self::Clip),
            _ if value.is_keyword("scroll") => Some(Self::Scroll),
            _ if value.is_keyword("auto") => Some(Self::Auto),
            _ => None,
        }
    }
}

impl FromStyleValue for Overscroll {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("auto") => Some(Self::Auto),
            _ if value.is_keyword("contain") => Some(Self::Contain),
            _ if value.is_keyword("none") => Some(Self::None),
            _ => None,
        }
    }
}

impl FromStyleValue for GridAutoFlow {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("row") => Some(Self::Row),
            _ if value.is_keyword("column") => Some(Self::Column),
            _ if value.is_keyword("dense") || value.is_keyword("row dense") => Some(Self::RowDense),
            _ if value.is_keyword("column dense") => Some(Self::ColumnDense),
            _ => None,
        }
    }
}

impl FromStyleValue for TouchAction {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("auto") => Some(Self::Auto),
            _ if value.is_keyword("none") => Some(Self::None),
            _ if value.is_keyword("manipulation") => Some(Self::Manipulation),
            _ if value.is_keyword("pan-x") => Some(Self::PanX),
            _ if value.is_keyword("pan-y") => Some(Self::PanY),
            _ if value.is_keyword("pinch-zoom") => Some(Self::PinchZoom),
            _ if value.is_keyword("pan-x pan-y") => Some(Self::PanXPanY),
            _ if value.is_keyword("pan-x pinch-zoom") => Some(Self::PanXPinchZoom),
            _ if value.is_keyword("pan-y pinch-zoom") => Some(Self::PanYPinchZoom),
            _ if value.is_keyword("pan-x pan-y pinch-zoom") => Some(Self::PanXPanYPinchZoom),
            _ => None,
        }
    }
}

impl FromStyleValue for LineHeight {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("normal") {
            return Some(Self::Normal);
        }
        if let Some(number) = value.number() {
            return Some(Self::Number(number));
        }
        match value.length()? {
            LengthPercentage::Px(value) => Some(Self::Px(value)),
            LengthPercentage::Percent(value) => Some(Self::Percent(value)),
            LengthPercentage::Calc(_) => None,
        }
    }
}

impl FromStyleValue for TextSpacing {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("normal") {
            return Some(Self::Normal);
        }
        Some(Self::Px(value.pixels()?))
    }
}

impl FromStyleValue for TextDecorationThickness {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("auto") {
            return Some(Self::Auto);
        }
        Some(Self::Px(value.pixels()?))
    }
}

impl FromStyleValue for ScrollbarLength {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("auto") {
            return Some(Self::Auto);
        }
        let pixels = value.pixels()?;
        (pixels >= 0.0).then_some(Self::Px(pixels))
    }
}

impl FromStyleValue for AutoColor {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("auto") {
            return Some(Self::Auto);
        }
        Some(Self::Color(value.color()?))
    }
}

impl FromStyleValue for ContainIntrinsicBlockSize {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("none") {
            return Some(Self::None);
        }
        let pixels = value.pixels()?;
        (pixels >= 0.0).then_some(Self::Length(pixels))
    }
}

impl FromStyleValue for ColorOrCurrent {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("currentcolor") {
            return Some(Self::CurrentColor);
        }
        Some(Self::Color(value.color()?))
    }
}

impl FromStyleValue for SvgPaint {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("none") {
            return Some(Self::None);
        }
        if value.is_keyword("currentcolor") {
            return Some(Self::CurrentColor);
        }
        Some(Self::Color(value.color()?))
    }
}

impl FromStyleValue for TextDecorationLine {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        // A rule set is authored as a sequence of keywords, and one identifier
        // names one rule, so only the single-rule spellings have a typed form.
        match value {
            _ if value.is_keyword("none") => Some(Self::NONE),
            _ if value.is_keyword("underline") => Some(Self {
                underline: true,
                ..Self::NONE
            }),
            _ if value.is_keyword("overline") => Some(Self {
                overline: true,
                ..Self::NONE
            }),
            _ if value.is_keyword("line-through") => Some(Self {
                line_through: true,
                ..Self::NONE
            }),
            _ => None,
        }
    }
}

impl FromStyleValue for MaterialSource {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            TypedValue::Asset(id) => Some(Self::Asset(*id)),
            TypedValue::Text(url) if !url.is_empty() => Some(Self::Url((*url).to_owned())),
            _ if value.is_keyword("none") => Some(Self::None),
            _ => None,
        }
    }
}

impl FromStyleValue for AudioCue {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            TypedValue::Asset(id) => Some(Self::asset(*id)),
            TypedValue::Text(url) if !url.is_empty() => Some(Self::url(*url)),
            _ if value.is_keyword("none") => Some(Self::NONE),
            _ => None,
        }
    }
}

impl FromStyleValue for Vec<TrackSize> {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            TypedValue::Tracks(tracks) if !tracks.is_empty() => tracks
                .iter()
                .map(|track| match track {
                    TrackComponent::Single(size) => Some(*size),
                    TrackComponent::Repeat { .. } | TrackComponent::LineNames(_) => None,
                })
                .collect(),
            _ => None,
        }
    }
}

impl FromStyleValue for Vec<TrackComponent> {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            TypedValue::Tracks(tracks) => Some(tracks.clone()),
            _ => value.is_keyword("none").then(Vec::new),
        }
    }
}

impl FromStyleValue for GeneratedContent {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        // A typed write names the text itself. An `attr()` is a specified
        // value the resolver reads as it stores the style, so no stored
        // `content` is one and nothing here writes one.
        Some(Self::Text(value.text()?.to_owned()))
    }
}

impl FromStyleValue for Perspective {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("none") {
            return Some(Self::None);
        }
        let distance = value.pixels()?;
        (distance >= 0.0).then_some(Self::Distance(distance))
    }
}

impl FromStyleValue for TransformOrigin {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        let TypedValue::Position(position) = value else {
            return None;
        };
        Some(Self {
            x: axis(position.x)?,
            y: axis(position.y)?,
        })
    }
}

impl FromStyleValue for Translate {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        let TypedValue::Position(position) = value else {
            return None;
        };
        Some(Self {
            x: axis(position.x)?,
            y: axis(position.y)?,
        })
    }
}

impl FromStyleValue for Scale {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        // One number scales both axes, which is what the authored form does
        // with a single value.
        let factor = value.number()?;
        Some(Self { x: factor, y: factor })
    }
}

impl FromStyleValue for OutlineStyle {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        // The row publishes these four spellings and the type has exactly four
        // variants, so the typed set is the authored one.
        match value {
            _ if value.is_keyword("none") => Some(Self::None),
            _ if value.is_keyword("solid") => Some(Self::Solid),
            _ if value.is_keyword("dotted") => Some(Self::Dotted),
            _ if value.is_keyword("dashed") => Some(Self::Dashed),
            _ => None,
        }
    }
}

impl FromStyleValue for BorderStyle {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("none") => Some(Self::None),
            _ if value.is_keyword("hidden") => Some(Self::Hidden),
            _ if value.is_keyword("solid") => Some(Self::Solid),
            _ if value.is_keyword("dotted") => Some(Self::Dotted),
            _ if value.is_keyword("dashed") => Some(Self::Dashed),
            _ if value.is_keyword("double") => Some(Self::Double),
            _ => None,
        }
    }
}

impl FromStyleValue for Float {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("none") => Some(Self::None),
            _ if value.is_keyword("left") => Some(Self::Left),
            _ if value.is_keyword("right") => Some(Self::Right),
            _ => None,
        }
    }
}

impl FromStyleValue for Clear {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("none") => Some(Self::None),
            _ if value.is_keyword("left") => Some(Self::Left),
            _ if value.is_keyword("right") => Some(Self::Right),
            _ if value.is_keyword("both") => Some(Self::Both),
            _ => None,
        }
    }
}

impl FromStyleValue for VerticalAlign {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("baseline") => Some(Self::Baseline),
            _ if value.is_keyword("top") => Some(Self::Top),
            _ if value.is_keyword("middle") => Some(Self::Middle),
            _ if value.is_keyword("bottom") => Some(Self::Bottom),
            _ if value.is_keyword("sub") => Some(Self::Sub),
            _ if value.is_keyword("super") => Some(Self::Super),
            _ if value.is_keyword("text-top") => Some(Self::TextTop),
            _ if value.is_keyword("text-bottom") => Some(Self::TextBottom),
            _ => Some(Self::Length(value.length()?)),
        }
    }
}

impl FromStyleValue for BoxDecorationBreak {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("slice") => Some(Self::Slice),
            _ if value.is_keyword("clone") => Some(Self::Clone),
            _ => None,
        }
    }
}

impl FromStyleValue for Isolation {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("auto") => Some(Self::Auto),
            _ if value.is_keyword("isolate") => Some(Self::Isolate),
            _ => None,
        }
    }
}

impl FromStyleValue for MaskClip {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("border-box") => Some(Self::BorderBox),
            _ if value.is_keyword("padding-box") => Some(Self::PaddingBox),
            _ if value.is_keyword("content-box") => Some(Self::ContentBox),
            _ if value.is_keyword("no-clip") => Some(Self::NoClip),
            _ => None,
        }
    }
}

impl FromStyleValue for TextDecorationSkipInk {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("auto") => Some(Self::Auto),
            _ if value.is_keyword("none") => Some(Self::None),
            _ => None,
        }
    }
}

impl FromStyleValue for ListStyleType {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("disc") => Some(Self::Disc),
            _ if value.is_keyword("circle") => Some(Self::Circle),
            _ if value.is_keyword("square") => Some(Self::Square),
            _ if value.is_keyword("decimal") => Some(Self::Decimal),
            _ if value.is_keyword("none") => Some(Self::None),
            _ => None,
        }
    }
}

impl FromStyleValue for ListStylePosition {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("outside") => Some(Self::Outside),
            _ if value.is_keyword("inside") => Some(Self::Inside),
            _ => None,
        }
    }
}

impl FromStyleValue for ScrollbarWidth {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("auto") => Some(Self::Auto),
            _ if value.is_keyword("thin") => Some(Self::Thin),
            _ if value.is_keyword("none") => Some(Self::None),
            _ => None,
        }
    }
}

impl FromStyleValue for ScrollbarGutter {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("auto") => Some(Self::Auto),
            _ if value.is_keyword("stable") => Some(Self::Stable),
            _ if value.is_keyword("stable both-edges") => Some(Self::StableBothEdges),
            _ => None,
        }
    }
}

impl FromStyleValue for ScrollBehavior {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("auto") => Some(Self::Auto),
            _ if value.is_keyword("smooth") => Some(Self::Smooth),
            _ => None,
        }
    }
}

impl FromStyleValue for OverflowAnchor {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("auto") => Some(Self::Auto),
            _ if value.is_keyword("none") => Some(Self::None),
            _ => None,
        }
    }
}

impl FromStyleValue for ContainerType {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("normal") => Some(Self::Normal),
            _ if value.is_keyword("inline-size") => Some(Self::InlineSize),
            _ if value.is_keyword("size") => Some(Self::Size),
            _ => None,
        }
    }
}

impl FromStyleValue for FlexDirection {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("row") => Some(Self::Row),
            _ if value.is_keyword("column") => Some(Self::Column),
            _ if value.is_keyword("row-reverse") => Some(Self::RowReverse),
            _ if value.is_keyword("column-reverse") => Some(Self::ColumnReverse),
            _ => None,
        }
    }
}

impl FromStyleValue for FlexWrap {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("nowrap") => Some(Self::NoWrap),
            _ if value.is_keyword("wrap") => Some(Self::Wrap),
            _ if value.is_keyword("wrap-reverse") => Some(Self::WrapReverse),
            _ => None,
        }
    }
}

impl FromStyleValue for JustifyContent {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("flex-start") => Some(Self::FlexStart),
            _ if value.is_keyword("flex-end") => Some(Self::FlexEnd),
            _ if value.is_keyword("center") => Some(Self::Center),
            _ if value.is_keyword("space-between") => Some(Self::SpaceBetween),
            _ if value.is_keyword("space-around") => Some(Self::SpaceAround),
            _ if value.is_keyword("space-evenly") => Some(Self::SpaceEvenly),
            _ if value.is_keyword("normal") => Some(Self::Normal),
            _ if value.is_keyword("start") => Some(Self::Start),
            _ if value.is_keyword("end") => Some(Self::End),
            _ if value.is_keyword("stretch") => Some(Self::Stretch),
            _ => None,
        }
    }
}

impl FromStyleValue for AlignItems {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("flex-start") => Some(Self::FlexStart),
            _ if value.is_keyword("flex-end") => Some(Self::FlexEnd),
            _ if value.is_keyword("center") => Some(Self::Center),
            _ if value.is_keyword("stretch") => Some(Self::Stretch),
            _ if value.is_keyword("baseline") => Some(Self::Baseline),
            _ if value.is_keyword("normal") => Some(Self::Normal),
            _ if value.is_keyword("start") => Some(Self::Start),
            _ if value.is_keyword("end") => Some(Self::End),
            _ if value.is_keyword("self-start") => Some(Self::SelfStart),
            _ if value.is_keyword("self-end") => Some(Self::SelfEnd),
            _ => None,
        }
    }
}

impl FromStyleValue for Option<AlignItems> {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("auto") {
            return Some(None);
        }
        AlignItems::from_typed_value(value).map(Some)
    }
}

impl FromStyleValue for AlignContent {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("flex-start") => Some(Self::FlexStart),
            _ if value.is_keyword("flex-end") => Some(Self::FlexEnd),
            _ if value.is_keyword("center") => Some(Self::Center),
            _ if value.is_keyword("space-between") => Some(Self::SpaceBetween),
            _ if value.is_keyword("space-around") => Some(Self::SpaceAround),
            _ if value.is_keyword("space-evenly") => Some(Self::SpaceEvenly),
            _ if value.is_keyword("stretch") => Some(Self::Stretch),
            _ if value.is_keyword("normal") => Some(Self::Normal),
            _ if value.is_keyword("start") => Some(Self::Start),
            _ if value.is_keyword("end") => Some(Self::End),
            _ => None,
        }
    }
}

impl FromStyleValue for FontStyle {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("normal") => Some(Self::Normal),
            _ if value.is_keyword("italic") => Some(Self::Italic),
            _ if value.is_keyword("oblique") => Some(Self::Oblique),
            _ => None,
        }
    }
}

impl FromStyleValue for AnchorName {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("none") {
            return Some(Self(Vec::new()));
        }
        let ident = crate::parser::advanced::parse_dashed_ident_str(value.text()?)?;
        Some(Self(vec![ident]))
    }
}

impl FromStyleValue for PositionAnchor {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("auto") {
            return Some(Self::Auto);
        }
        if value.is_keyword("none") {
            return Some(Self::None);
        }
        let ident = crate::parser::advanced::parse_dashed_ident_str(value.text()?)?;
        Some(Self::Name(ident))
    }
}

impl FromStyleValue for NavTarget {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("auto") {
            return Some(Self::Auto);
        }
        crate::parser::advanced::parse_nav_id_str(value.text()?).map(Self::Id)
    }
}

impl FromStyleValue for PositionArea {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("none") => Some(Self::None),
            _ if value.is_keyword("top") || value.is_keyword("top center") => Some(Self::Area {
                side: PositionSide::Top,
                alignment: PositionAlignment::Center,
            }),
            _ if value.is_keyword("top span-right") => Some(Self::Area {
                side: PositionSide::Top,
                alignment: PositionAlignment::Start,
            }),
            _ if value.is_keyword("top span-left") => Some(Self::Area {
                side: PositionSide::Top,
                alignment: PositionAlignment::End,
            }),
            _ if value.is_keyword("bottom") || value.is_keyword("bottom center") => Some(Self::Area {
                side: PositionSide::Bottom,
                alignment: PositionAlignment::Center,
            }),
            _ if value.is_keyword("bottom span-right") => Some(Self::Area {
                side: PositionSide::Bottom,
                alignment: PositionAlignment::Start,
            }),
            _ if value.is_keyword("bottom span-left") => Some(Self::Area {
                side: PositionSide::Bottom,
                alignment: PositionAlignment::End,
            }),
            _ if value.is_keyword("left") || value.is_keyword("left center") => Some(Self::Area {
                side: PositionSide::Left,
                alignment: PositionAlignment::Center,
            }),
            _ if value.is_keyword("left span-bottom") => Some(Self::Area {
                side: PositionSide::Left,
                alignment: PositionAlignment::Start,
            }),
            _ if value.is_keyword("left span-top") => Some(Self::Area {
                side: PositionSide::Left,
                alignment: PositionAlignment::End,
            }),
            _ if value.is_keyword("right") || value.is_keyword("right center") => Some(Self::Area {
                side: PositionSide::Right,
                alignment: PositionAlignment::Center,
            }),
            _ if value.is_keyword("right span-bottom") => Some(Self::Area {
                side: PositionSide::Right,
                alignment: PositionAlignment::Start,
            }),
            _ if value.is_keyword("right span-top") => Some(Self::Area {
                side: PositionSide::Right,
                alignment: PositionAlignment::End,
            }),
            _ => None,
        }
    }
}

impl FromStyleValue for PositionTryFallbacks {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            _ if value.is_keyword("none") => Some(Self::NONE),
            _ if value.is_keyword("flip-block") => Some(Self {
                flip_block: true,
                flip_inline: false,
            }),
            _ if value.is_keyword("flip-inline") => Some(Self {
                flip_block: false,
                flip_inline: true,
            }),
            _ if value.is_keyword("flip-block flip-inline") || value.is_keyword("flip-inline flip-block") => {
                Some(Self {
                    flip_block: true,
                    flip_inline: true,
                })
            }
            _ => None,
        }
    }
}

impl FromStyleValue for InterestDelay {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        if value.is_keyword("normal") {
            return Some(Self::Normal);
        }
        match value {
            TypedValue::Duration(seconds) if *seconds >= 0.0 => Some(Self::Seconds(*seconds)),
            _ => None,
        }
    }
}

/// One axis of a typed position as a length the cascade stores.
fn axis(length: UiLengthPercentage) -> Option<LengthPercentage> {
    if !length.value.is_finite() {
        return None;
    }
    match length.unit {
        UiLengthPercentageUnit::Px => Some(LengthPercentage::Px(length.value)),
        UiLengthPercentageUnit::Percent => Some(LengthPercentage::Percent(length.value)),
        _ => None,
    }
}
