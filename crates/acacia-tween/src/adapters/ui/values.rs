use super::*;
use acacia_ui_api::{
    UiAngle, UiLengthPercentage, UiPosition2, UiPropertyValue, UiPropertyValueData, UiPropertyValueKind,
};
use acacia_ui_style::{
    ComputedStyle, CssProperty, LengthPercentage as Length, LengthPercentageAuto as Auto, descriptor,
};
use glam::{Vec2, Vec4};

mod geometry;

#[derive(Clone, Copy, Debug)]
pub(super) enum Shape {
    Number,
    Pixels,
    Radians,
    Position,
    Scale,
    Color { linear: bool },
}
impl Shape {
    pub(super) fn restoration_token(self) -> Value {
        match self {
            Self::Number | Self::Pixels | Self::Radians => Value::from_f32(0.),
            Self::Position | Self::Scale => Value::Vec2(Vec2::ZERO),
            Self::Color { linear: true } => Value::Vec4(Vec4::ZERO),
            Self::Color { linear: false } => Value::Color(acacia_core::Color::CLEAR),
        }
    }

    pub(super) fn resolve(property: UiPropertyId, shape: ValueShape) -> Result<Self, TweenError> {
        let row = descriptor(property).ok_or(TweenError::MissingBinding)?;
        let kinds = row.value_kinds();
        let has = |kind| kinds.contains(&kind);
        match shape {
            ValueShape::Float if has(UiPropertyValueKind::LengthPercentage) => Ok(Self::Pixels),
            ValueShape::Float if has(UiPropertyValueKind::Number) => Ok(Self::Number),
            ValueShape::Float if has(UiPropertyValueKind::Angle) => Ok(Self::Radians),
            ValueShape::Vec2 if property == CssProperty::Scale(Default::default()).id() => Ok(Self::Scale),
            ValueShape::Vec2 if has(UiPropertyValueKind::Position2) => Ok(Self::Position),
            ValueShape::Vec4 if has(UiPropertyValueKind::Color) => Ok(Self::Color { linear: true }),
            ValueShape::Color if has(UiPropertyValueKind::Color) => Ok(Self::Color { linear: false }),
            _ => Err(TweenError::TypeMismatch),
        }
    }
    // Easing may overshoot a valid endpoint. CSS's bounded values saturate;
    // reaching a bound does not invalidate the element or retire playback.
    pub(super) fn sampled_declaration(self, property: UiPropertyId, value: Value) -> Option<CssProperty> {
        let value = match value_ops::validated(value)? {
            Value::Vec4(v) => Value::Vec4(v.clamp(Vec4::ZERO, Vec4::ONE)),
            ref v @ Value::Color(_) => value_ops::saturated(v),
            Value::Float(v) => {
                let v = v as f32;
                Value::from_f32(match descriptor(property)?.name() {
                    "opacity" => v.clamp(0., 1.),
                    "font-weight" => v.clamp(1., 1000.),
                    "aspect-ratio" => v.max(f32::MIN_POSITIVE),
                    "width"
                    | "height"
                    | "min-width"
                    | "max-width"
                    | "min-height"
                    | "max-height"
                    | "flex-grow"
                    | "flex-shrink"
                    | "flex-basis"
                    | "row-gap"
                    | "column-gap"
                    | "padding-top"
                    | "padding-right"
                    | "padding-bottom"
                    | "padding-left"
                    | "border-top-width"
                    | "border-right-width"
                    | "border-bottom-width"
                    | "border-left-width"
                    | "border-top-left-radius"
                    | "border-top-right-radius"
                    | "border-bottom-left-radius"
                    | "border-bottom-right-radius"
                    | "font-size"
                    | "line-height"
                    | "text-decoration-thickness"
                    | "outline-width" => v.max(0.),
                    _ => v,
                })
            }
            value => value,
        };
        self.declaration(property, value)
    }

    pub(super) fn declaration(self, property: UiPropertyId, value: Value) -> Option<CssProperty> {
        let value = value_ops::validated(value)?;
        let data = match (self, value) {
            (Self::Number, Value::Float(value)) => UiPropertyValueData::Number(value),
            (Self::Pixels, Value::Float(value)) => {
                UiPropertyValueData::LengthPercentage(UiLengthPercentage::px(value as f32))
            }
            (Self::Radians, Value::Float(value)) => UiPropertyValueData::Angle(UiAngle::radians(value as f32)),
            (Self::Position, Value::Vec2(value)) => UiPropertyValueData::Position2(UiPosition2 {
                x: UiLengthPercentage::px(value.x),
                y: UiLengthPercentage::px(value.y),
            }),
            (Self::Scale, Value::Vec2(value)) => {
                return Some(CssProperty::Scale(acacia_ui_style::transform::Scale {
                    x: value.x,
                    y: value.y,
                }));
            }
            (Self::Color { linear: true }, Value::Vec4(value)) => {
                UiPropertyValueData::Color(acacia_ui_paint::linear_to_srgb(value.to_array()))
            }
            (Self::Color { linear: false }, Value::Color(value)) => {
                UiPropertyValueData::Color([value.r, value.g, value.b, value.a])
            }
            _ => return None,
        };
        let parsed = descriptor(property)?
            .declaration_from_value(&UiPropertyValue::new(data), &[])
            .ok()?;
        // CSS numeric domains are enforced at the native target boundary too.
        let valid = match &parsed {
            CssProperty::Opacity(v) => (0. ..=1.).contains(v),
            CssProperty::AspectRatio(Some(v)) => *v > 0.,
            CssProperty::FlexGrow(v) | CssProperty::FlexShrink(v) | CssProperty::OutlineWidth(v) => *v >= 0.,
            CssProperty::Width(Auto::Px(v))
            | CssProperty::Height(Auto::Px(v))
            | CssProperty::MinWidth(Auto::Px(v))
            | CssProperty::MinHeight(Auto::Px(v))
            | CssProperty::MaxWidth(Auto::Px(v))
            | CssProperty::MaxHeight(Auto::Px(v))
            | CssProperty::FlexBasis(Auto::Px(v))
            | CssProperty::PaddingTop(Length::Px(v))
            | CssProperty::PaddingRight(Length::Px(v))
            | CssProperty::PaddingBottom(Length::Px(v))
            | CssProperty::PaddingLeft(Length::Px(v))
            | CssProperty::BorderTopWidth(Length::Px(v))
            | CssProperty::BorderRightWidth(Length::Px(v))
            | CssProperty::BorderBottomWidth(Length::Px(v))
            | CssProperty::BorderLeftWidth(Length::Px(v))
            | CssProperty::BorderTopLeftRadius(Length::Px(v))
            | CssProperty::BorderTopRightRadius(Length::Px(v))
            | CssProperty::BorderBottomLeftRadius(Length::Px(v))
            | CssProperty::BorderBottomRightRadius(Length::Px(v))
            | CssProperty::RowGap(Length::Px(v))
            | CssProperty::ColumnGap(Length::Px(v))
            | CssProperty::FontSize(Length::Px(v))
            | CssProperty::LineHeight(acacia_ui_style::LineHeight::Px(v))
            | CssProperty::TextDecorationThickness(acacia_ui_style::TextDecorationThickness::Px(v)) => *v >= 0.,
            _ => true,
        };
        valid.then_some(parsed)
    }
    pub(super) fn read(
        self,
        state: &MountedUiInstance,
        element: UiElementId,
        property: UiPropertyId,
        metrics: Option<&acacia_ui_paint::UiImageMetrics>,
    ) -> Option<Value> {
        let index = state.resolve(element).ok()?;
        let style = state.style(index);
        let parsed = descriptor(property)?.computed_declaration(style)?;
        match self {
            Self::Number | Self::Pixels | Self::Radians => scalar(state, index, style, &parsed).map(Value::from_f32),
            Self::Scale => Some(Value::Vec2(Vec2::new(style.scale.x, style.scale.y))),
            Self::Position => geometry::position(state, index, &parsed, metrics).map(Value::Vec2),
            Self::Color { linear } => {
                let color = match parsed {
                    CssProperty::Color(v)
                    | CssProperty::BackgroundColor(v)
                    | CssProperty::BorderTopColor(v)
                    | CssProperty::BorderRightColor(v)
                    | CssProperty::BorderBottomColor(v)
                    | CssProperty::BorderLeftColor(v) => v,
                    CssProperty::OutlineColor(v) | CssProperty::TextDecorationColor(v) => v.resolve(style.color),
                    _ => return None,
                };
                if linear {
                    Some(Value::Vec4(Vec4::from(acacia_ui_paint::srgb_to_linear([
                        color.r, color.g, color.b, color.a,
                    ]))))
                } else {
                    Some(Value::Color(acacia_core::Color::new(
                        color.r, color.g, color.b, color.a,
                    )))
                }
            }
        }
    }
}
fn scalar(state: &MountedUiInstance, index: u32, style: &ComputedStyle, parsed: &CssProperty) -> Option<f32> {
    use CssProperty::*;
    Some(match *parsed {
        Opacity(v) | FlexGrow(v) | FlexShrink(v) | OutlineWidth(v) | OutlineOffset(v) => v,
        FontWeight(v) => v.into(),
        AspectRatio(v) => v.or_else(|| {
            let size = geometry::own_size(state, index, false)?;
            (size.y > 0.).then_some(size.x / size.y)
        })?,
        LineHeight(v) => v.resolve(style.font_size),
        LetterSpacing(v) | WordSpacing(v) => v.resolve(),
        FontSize(Length::Px(v)) => v,
        TextDecorationThickness(acacia_ui_style::TextDecorationThickness::Px(v)) => v,
        Rotate(v) => v.radians(),
        Scale(v) => v.x,
        Width(v) | Height(v) | MinWidth(v) | MinHeight(v) | MaxWidth(v) | MaxHeight(v) | FlexBasis(v) | Top(v)
        | Right(v) | Bottom(v) | Left(v) | MarginTop(v) | MarginRight(v) | MarginBottom(v) | MarginLeft(v) => {
            geometry::auto_length(state, index, parsed, v)?
        }
        PaddingTop(v)
        | PaddingRight(v)
        | PaddingBottom(v)
        | PaddingLeft(v)
        | BorderTopWidth(v)
        | BorderRightWidth(v)
        | BorderBottomWidth(v)
        | BorderLeftWidth(v)
        | BorderTopLeftRadius(v)
        | BorderTopRightRadius(v)
        | BorderBottomLeftRadius(v)
        | BorderBottomRightRadius(v)
        | RowGap(v)
        | ColumnGap(v) => geometry::length(state, index, parsed, v)?,
        _ => return None,
    })
}
