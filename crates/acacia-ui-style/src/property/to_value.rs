//! Reading a declaration back as a canonical typed value.
//!
//! This is [`super::from_value`] run the other way. A registry row says which
//! declaration a computed style holds for it; the conversions below say which
//! canonical value that declaration's payload is, and [`TypedValue::write`]
//! lays the value out, pushing whatever it refers to into the arena of the
//! message that will carry it.
//!
//! One rule ties the two files together: a value read here and written back
//! through [`super::from_value`] leaves the style as it was. A payload the
//! typed surface cannot write -- several text-decoration lines at once, a
//! background position measured from the far edge -- therefore reads as
//! nothing rather than as an approximation that would write something else.

use acacia_core::Color;
use acacia_ui_api::audio_cue::AudioCueSource;
use acacia_ui_api::{AbiType, UiKeywordId, UiLengthPercentage, UiPosition2, UiSliceRef, UiStringRef};

use super::from_value::TypedValue;
use super::*;
use crate::transform::{Perspective, Scale, TransformOrigin, Translate};

mod compound;

/// Where a value being read puts the bytes it refers to.
///
/// A string or a list inside a canonical value is an offset into the message
/// that carries the value, so reading one needs somewhere to put the bytes.
/// The style engine owns no message; whoever asks for the value does.
pub trait UiValueArena {
    /// Copy `text` in and answer the reference that names it.
    fn push_str(&mut self, text: &str) -> UiStringRef;

    /// Encode `items` in and answer the reference that names them.
    fn push_slice<T: AbiType>(&mut self, items: &[T]) -> UiSliceRef<T>;
}

/// Says which canonical typed value one longhand's declaration payload is.
///
/// Implemented for the type each registry row stores, beside the
/// [`super::from_value::FromStyleValue`] it undoes.
pub(crate) trait ToStyleValue {
    /// This payload as a typed value, or `None` when no value says it.
    fn to_typed_value(&self) -> Option<TypedValue<'_>>;
}

/// The keyword spelled `spelling`.
pub(crate) fn keyword(spelling: &str) -> TypedValue<'static> {
    TypedValue::Keyword(UiKeywordId::from_spelling(spelling))
}

/// A stored length in the unit it is stored in.
fn length(value: LengthPercentage) -> Option<UiLengthPercentage> {
    match value {
        LengthPercentage::Px(value) => Some(UiLengthPercentage::px(value)),
        LengthPercentage::Percent(value) => Some(UiLengthPercentage::percent(value)),
        LengthPercentage::Calc(_) => None,
    }
}

fn pixels(value: f32) -> TypedValue<'static> {
    TypedValue::Length(UiLengthPercentage::px(value))
}

fn color(value: Color) -> TypedValue<'static> {
    TypedValue::Color([value.r, value.g, value.b, value.a])
}

fn position(x: LengthPercentage, y: LengthPercentage) -> Option<TypedValue<'static>> {
    Some(TypedValue::Position(UiPosition2 {
        x: length(x)?,
        y: length(y)?,
    }))
}

// Payloads without a canonical ABI representation.
macro_rules! no_typed_form {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl ToStyleValue for $ty {
                fn to_typed_value(&self) -> Option<TypedValue<'_>> {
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

impl ToStyleValue for LengthPercentage {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        length(*self).map(TypedValue::Length)
    }
}

impl ToStyleValue for CornerRadius {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        (self.x == self.y).then(|| self.x.to_typed_value()).flatten()
    }
}

impl ToStyleValue for LengthPercentageAuto {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match *self {
            Self::Auto => keyword("auto"),
            Self::None => keyword("none"),
            Self::MinContent => keyword("min-content"),
            Self::MaxContent => keyword("max-content"),
            Self::FitContent => keyword("fit-content"),
            Self::Content => keyword("content"),
            Self::Px(value) => pixels(value),
            Self::Percent(value) => TypedValue::Length(UiLengthPercentage::percent(value)),
            Self::Calc(_) => return None,
        })
    }
}

impl ToStyleValue for Color {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(color(*self))
    }
}

impl ToStyleValue for f32 {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(TypedValue::Number(f64::from(*self)))
    }
}

impl ToStyleValue for i32 {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(TypedValue::Integer(i64::from(*self)))
    }
}

impl ToStyleValue for u16 {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(TypedValue::Number(f64::from(*self)))
    }
}

impl ToStyleValue for Option<f32> {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match *self {
            None => keyword("auto"),
            Some(ratio) => TypedValue::Number(f64::from(ratio)),
        })
    }
}

impl ToStyleValue for String {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(TypedValue::Text(self))
    }
}

impl ToStyleValue for Option<String> {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match self {
            None => keyword("none"),
            Some(text) => TypedValue::Text(text),
        })
    }
}

impl ToStyleValue for ZIndex {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match *self {
            Self::Auto => keyword("auto"),
            Self::Integer(value) => TypedValue::Integer(i64::from(value)),
        })
    }
}

/// A picture reads as nothing, since writing back the fallback alone would
/// drop the picture.
impl ToStyleValue for Cursor {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        self.keyword().map(keyword)
    }
}

impl ToStyleValue for Overflow {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Visible => "visible",
            Self::Hidden => "hidden",
            Self::Clip => "clip",
            Self::Scroll => "scroll",
            Self::Auto => "auto",
        }))
    }
}

impl ToStyleValue for Overscroll {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Auto => "auto",
            Self::Contain => "contain",
            Self::None => "none",
        }))
    }
}

impl ToStyleValue for GridAutoFlow {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Row => "row",
            Self::Column => "column",
            Self::RowDense => "row dense",
            Self::ColumnDense => "column dense",
        }))
    }
}

impl ToStyleValue for TouchAction {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Auto => "auto",
            Self::None => "none",
            Self::Manipulation => "manipulation",
            Self::PanX => "pan-x",
            Self::PanY => "pan-y",
            Self::PinchZoom => "pinch-zoom",
            Self::PanXPanY => "pan-x pan-y",
            Self::PanXPinchZoom => "pan-x pinch-zoom",
            Self::PanYPinchZoom => "pan-y pinch-zoom",
            Self::PanXPanYPinchZoom => "pan-x pan-y pinch-zoom",
        }))
    }
}

impl ToStyleValue for LineHeight {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match *self {
            Self::Normal => keyword("normal"),
            Self::Number(value) => TypedValue::Number(f64::from(value)),
            Self::Px(value) => pixels(value),
            Self::Percent(value) => TypedValue::Length(UiLengthPercentage::percent(value)),
        })
    }
}

impl ToStyleValue for TextSpacing {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match *self {
            Self::Normal => keyword("normal"),
            Self::Px(value) => pixels(value),
        })
    }
}

impl ToStyleValue for TextDecorationThickness {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match *self {
            Self::Auto => keyword("auto"),
            Self::Px(value) => pixels(value),
        })
    }
}

impl ToStyleValue for ScrollbarLength {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match *self {
            Self::Auto => keyword("auto"),
            Self::Px(value) => pixels(value),
        })
    }
}

impl ToStyleValue for AutoColor {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match *self {
            Self::Auto => keyword("auto"),
            Self::Color(value) => color(value),
        })
    }
}

impl ToStyleValue for ContainIntrinsicBlockSize {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        match *self {
            Self::None => Some(keyword("none")),
            Self::Length(value) => Some(pixels(value)),
            Self::AutoLength(_) => None,
        }
    }
}

impl ToStyleValue for ColorOrCurrent {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match *self {
            Self::CurrentColor => keyword("currentcolor"),
            Self::Color(value) => color(value),
        })
    }
}

impl ToStyleValue for SvgPaint {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match *self {
            Self::None => keyword("none"),
            Self::CurrentColor => keyword("currentcolor"),
            Self::Color(value) => color(value),
        })
    }
}

impl ToStyleValue for TextDecorationLine {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        // One identifier names one rule, so a set of several has no keyword.
        match (self.underline, self.overline, self.line_through) {
            (false, false, false) => Some(keyword("none")),
            (true, false, false) => Some(keyword("underline")),
            (false, true, false) => Some(keyword("overline")),
            (false, false, true) => Some(keyword("line-through")),
            _ => None,
        }
    }
}

impl ToStyleValue for BackgroundImage {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        match self {
            // No image is not an empty url, and the row takes no keyword that
            // would say so.
            Self::None => None,
            Self::Url(url) => Some(TypedValue::Text(url)),
            Self::Gradient(gradient) => Some(TypedValue::Gradient(gradient.clone())),
        }
    }
}

impl ToStyleValue for Vec<BackgroundImage> {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        match self.as_slice() {
            [single] => single.to_typed_value(),
            _ => None,
        }
    }
}

impl ToStyleValue for MaterialSource {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        match self {
            Self::None => Some(keyword("none")),
            Self::Url(url) => Some(TypedValue::Text(url)),
            Self::Asset(id) => Some(TypedValue::Asset(*id)),
        }
    }
}

impl ToStyleValue for AudioCue {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        if (self.volume - 1.0).abs() > f32::EPSILON && !self.is_none() {
            // Non-unity gain is not encoded in a single asset/string scalar.
            return None;
        }
        match &self.source {
            AudioCueSource::None => Some(keyword("none")),
            AudioCueSource::Url(url) => Some(TypedValue::Text(url)),
            AudioCueSource::Asset(id) => Some(TypedValue::Asset(*id)),
        }
    }
}

impl ToStyleValue for BackgroundPosition {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        match (self.x, self.y) {
            (BackgroundPositionAxis::Offset(x), BackgroundPositionAxis::Offset(y)) => position(x, y),
            _ => None,
        }
    }
}

impl ToStyleValue for Vec<BackgroundPosition> {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        match self.as_slice() {
            [single] => single.to_typed_value(),
            _ => None,
        }
    }
}

impl ToStyleValue for Vec<BackgroundBox> {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        let [single] = self.as_slice() else {
            return None;
        };
        Some(keyword(match single {
            BackgroundBox::BorderBox => "border-box",
            BackgroundBox::PaddingBox => "padding-box",
            BackgroundBox::ContentBox => "content-box",
        }))
    }
}

impl ToStyleValue for Vec<TrackSize> {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(TypedValue::Tracks(
            self.iter().copied().map(TrackComponent::Single).collect(),
        ))
    }
}

impl ToStyleValue for Vec<TrackComponent> {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        if self.is_empty() {
            return Some(keyword("none"));
        }
        if self.iter().any(|c| matches!(c, TrackComponent::LineNames(_))) {
            return None;
        }
        Some(TypedValue::Tracks(self.clone()))
    }
}

impl ToStyleValue for GeneratedContent {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        match self {
            Self::Text(text) => Some(TypedValue::Text(text)),
            // No box is not an empty one, and unread attr()/parts are not stored.
            Self::None | Self::Normal | Self::Attr(_) | Self::Parts(_) => None,
        }
    }
}

impl ToStyleValue for Perspective {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match *self {
            Self::None => keyword("none"),
            Self::Distance(distance) => pixels(distance),
        })
    }
}

impl ToStyleValue for TransformOrigin {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        position(self.x, self.y)
    }
}

impl ToStyleValue for Translate {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        position(self.x, self.y)
    }
}

impl ToStyleValue for Scale {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        // One number scales both axes, so two different factors have none.
        (self.x == self.y).then(|| TypedValue::Number(f64::from(self.x)))
    }
}

impl ToStyleValue for OutlineStyle {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::None => "none",
            Self::Solid => "solid",
            Self::Dotted => "dotted",
            Self::Dashed => "dashed",
        }))
    }
}

impl ToStyleValue for BorderStyle {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::None => "none",
            Self::Hidden => "hidden",
            Self::Solid => "solid",
            Self::Dotted => "dotted",
            Self::Dashed => "dashed",
            Self::Double => "double",
        }))
    }
}

impl ToStyleValue for Float {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::None => "none",
            Self::Left => "left",
            Self::Right => "right",
        }))
    }
}

impl ToStyleValue for Clear {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::None => "none",
            Self::Left => "left",
            Self::Right => "right",
            Self::Both => "both",
        }))
    }
}

impl ToStyleValue for VerticalAlign {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match *self {
            Self::Baseline => keyword("baseline"),
            Self::Top => keyword("top"),
            Self::Middle => keyword("middle"),
            Self::Bottom => keyword("bottom"),
            Self::Sub => keyword("sub"),
            Self::Super => keyword("super"),
            Self::TextTop => keyword("text-top"),
            Self::TextBottom => keyword("text-bottom"),
            Self::Length(len) => TypedValue::Length(length(len)?),
        })
    }
}

impl ToStyleValue for BoxDecorationBreak {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Slice => "slice",
            Self::Clone => "clone",
        }))
    }
}

impl ToStyleValue for Isolation {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Auto => "auto",
            Self::Isolate => "isolate",
        }))
    }
}

impl ToStyleValue for MaskClip {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::BorderBox => "border-box",
            Self::PaddingBox => "padding-box",
            Self::ContentBox => "content-box",
            Self::NoClip => "no-clip",
        }))
    }
}

impl ToStyleValue for TextDecorationSkipInk {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Auto => "auto",
            Self::None => "none",
        }))
    }
}

impl ToStyleValue for ListStyleType {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Disc => "disc",
            Self::Circle => "circle",
            Self::Square => "square",
            Self::Decimal => "decimal",
            Self::None => "none",
        }))
    }
}

impl ToStyleValue for ListStylePosition {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Outside => "outside",
            Self::Inside => "inside",
        }))
    }
}

impl ToStyleValue for ScrollbarWidth {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Auto => "auto",
            Self::Thin => "thin",
            Self::None => "none",
        }))
    }
}

impl ToStyleValue for ScrollbarGutter {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Auto => "auto",
            Self::Stable => "stable",
            Self::StableBothEdges => "stable both-edges",
        }))
    }
}

impl ToStyleValue for ScrollBehavior {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Auto => "auto",
            Self::Smooth => "smooth",
        }))
    }
}

impl ToStyleValue for OverflowAnchor {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Auto => "auto",
            Self::None => "none",
        }))
    }
}

impl ToStyleValue for ContainerType {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Normal => "normal",
            Self::InlineSize => "inline-size",
            Self::Size => "size",
        }))
    }
}

impl ToStyleValue for FlexDirection {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Row => "row",
            Self::Column => "column",
            Self::RowReverse => "row-reverse",
            Self::ColumnReverse => "column-reverse",
        }))
    }
}

impl ToStyleValue for FlexWrap {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::NoWrap => "nowrap",
            Self::Wrap => "wrap",
            Self::WrapReverse => "wrap-reverse",
        }))
    }
}

impl ToStyleValue for JustifyContent {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::FlexStart => "flex-start",
            Self::FlexEnd => "flex-end",
            Self::Center => "center",
            Self::SpaceBetween => "space-between",
            Self::SpaceAround => "space-around",
            Self::SpaceEvenly => "space-evenly",
            Self::Normal => "normal",
            Self::Start => "start",
            Self::End => "end",
            Self::Stretch => "stretch",
        }))
    }
}

impl ToStyleValue for AlignItems {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::FlexStart => "flex-start",
            Self::FlexEnd => "flex-end",
            Self::Center => "center",
            Self::Stretch => "stretch",
            Self::Baseline => "baseline",
            Self::Normal => "normal",
            Self::Start => "start",
            Self::End => "end",
            Self::SelfStart => "self-start",
            Self::SelfEnd => "self-end",
        }))
    }
}

impl ToStyleValue for Option<AlignItems> {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        match self {
            None => Some(keyword("auto")),
            Some(v) => v.to_typed_value(),
        }
    }
}

impl ToStyleValue for AlignContent {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::FlexStart => "flex-start",
            Self::FlexEnd => "flex-end",
            Self::Center => "center",
            Self::SpaceBetween => "space-between",
            Self::SpaceAround => "space-around",
            Self::SpaceEvenly => "space-evenly",
            Self::Stretch => "stretch",
            Self::Normal => "normal",
            Self::Start => "start",
            Self::End => "end",
        }))
    }
}

impl ToStyleValue for FontStyle {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::Normal => "normal",
            Self::Italic => "italic",
            Self::Oblique => "oblique",
        }))
    }
}

impl ToStyleValue for AnchorName {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        match self.0.as_slice() {
            [] => Some(keyword("none")),
            [single] => Some(TypedValue::Text(single)),
            _ => None,
        }
    }
}

impl ToStyleValue for PositionAnchor {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match self {
            Self::Auto => keyword("auto"),
            Self::None => keyword("none"),
            Self::Name(name) => TypedValue::Text(name),
        })
    }
}

impl ToStyleValue for NavTarget {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match self {
            Self::Auto => keyword("auto"),
            Self::Id(id) => TypedValue::Text(id),
        })
    }
}

impl ToStyleValue for PositionArea {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match self {
            Self::None => "none",
            Self::Area {
                side: PositionSide::Top,
                alignment: PositionAlignment::Center,
            } => "top",
            Self::Area {
                side: PositionSide::Top,
                alignment: PositionAlignment::Start,
            } => "top span-right",
            Self::Area {
                side: PositionSide::Top,
                alignment: PositionAlignment::End,
            } => "top span-left",
            Self::Area {
                side: PositionSide::Bottom,
                alignment: PositionAlignment::Center,
            } => "bottom",
            Self::Area {
                side: PositionSide::Bottom,
                alignment: PositionAlignment::Start,
            } => "bottom span-right",
            Self::Area {
                side: PositionSide::Bottom,
                alignment: PositionAlignment::End,
            } => "bottom span-left",
            Self::Area {
                side: PositionSide::Left,
                alignment: PositionAlignment::Center,
            } => "left",
            Self::Area {
                side: PositionSide::Left,
                alignment: PositionAlignment::Start,
            } => "left span-bottom",
            Self::Area {
                side: PositionSide::Left,
                alignment: PositionAlignment::End,
            } => "left span-top",
            Self::Area {
                side: PositionSide::Right,
                alignment: PositionAlignment::Center,
            } => "right",
            Self::Area {
                side: PositionSide::Right,
                alignment: PositionAlignment::Start,
            } => "right span-bottom",
            Self::Area {
                side: PositionSide::Right,
                alignment: PositionAlignment::End,
            } => "right span-top",
        }))
    }
}

impl ToStyleValue for PositionTryFallbacks {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(keyword(match (self.flip_block, self.flip_inline) {
            (false, false) => "none",
            (true, false) => "flip-block",
            (false, true) => "flip-inline",
            (true, true) => "flip-block flip-inline",
        }))
    }
}

impl ToStyleValue for InterestDelay {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(match *self {
            Self::Normal => keyword("normal"),
            Self::Seconds(seconds) => TypedValue::Duration(seconds),
        })
    }
}
