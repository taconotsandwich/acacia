mod geometry;

use acacia_ui_api::motion::{UiPropertyError, UiPropertyValueShape};
use acacia_ui_api::{
    UiAngle, UiElementId, UiLengthPercentage, UiPosition2, UiPropertyId, UiPropertyValue, UiPropertyValueData,
    UiPropertyValueKind,
};
use acacia_ui_style::{
    ComputedStyle, CssProperty, LengthPercentage as Length, LengthPercentageAuto as Auto, descriptor,
};
use acacia_value::{Value, ValueShape};
use glam::{Vec2, Vec4};

use crate::mounted::MountedUiInstance;

pub(super) fn validated_value(value: Value) -> Option<Value> {
    let finite = match value {
        Value::Float(v) => v.is_finite(),
        Value::Vec2(v) => v.is_finite(),
        Value::Vec3(v) => v.is_finite(),
        Value::Vec4(v) => v.is_finite(),
        Value::Color(c) => c.r.is_finite() && c.g.is_finite() && c.b.is_finite() && c.a.is_finite(),
        _ => true,
    };
    finite.then_some(value)
}

fn saturate_color(value: Value) -> Value {
    match value {
        Value::Color(c) => Value::Color(acacia_core::Color::new(
            c.r.clamp(0.0, 1.0),
            c.g.clamp(0.0, 1.0),
            c.b.clamp(0.0, 1.0),
            c.a.clamp(0.0, 1.0),
        )),
        other => other,
    }
}

pub(super) fn resolve_shape(
    property: UiPropertyId,
    shape: ValueShape,
) -> Result<UiPropertyValueShape, UiPropertyError> {
    let row = descriptor(property).ok_or(UiPropertyError::BindingInvalidated)?;
    let kinds = row.value_kinds();
    let has = |kind| kinds.contains(&kind);
    match shape {
        ValueShape::Float if has(UiPropertyValueKind::LengthPercentage) => Ok(UiPropertyValueShape::Pixels),
        ValueShape::Float if has(UiPropertyValueKind::Number) => Ok(UiPropertyValueShape::Number),
        ValueShape::Float if has(UiPropertyValueKind::Angle) => Ok(UiPropertyValueShape::Radians),
        ValueShape::Vec2 if property == CssProperty::Scale(Default::default()).id() => Ok(UiPropertyValueShape::Scale),
        ValueShape::Vec2 if has(UiPropertyValueKind::Position2) => Ok(UiPropertyValueShape::Position),
        ValueShape::Vec4 if has(UiPropertyValueKind::Color) => Ok(UiPropertyValueShape::Color { linear: true }),
        ValueShape::Color if has(UiPropertyValueKind::Color) => Ok(UiPropertyValueShape::Color { linear: false }),
        _ => Err(UiPropertyError::UnsupportedProperty),
    }
}

// Easing may overshoot a valid endpoint. CSS's bounded values saturate;
// reaching a bound does not invalidate the element or retire playback.
pub(super) fn sampled_write(shape: UiPropertyValueShape, property: UiPropertyId, value: Value) -> Option<Sample> {
    if let (UiPropertyValueShape::Position, Value::Vec2(position)) = (shape, &value)
        && position.is_finite()
    {
        // A position has no range a declaration check refuses, so the row
        // converts it where it is stored.
        return Some(Sample::Value(UiPropertyValue::new(UiPropertyValueData::Position2(
            UiPosition2 {
                x: UiLengthPercentage::px(position.x),
                y: UiLengthPercentage::px(position.y),
            },
        ))));
    }
    sampled_declaration(shape, property, value).map(Sample::Declaration)
}

/// One sampled value, ready to write onto its element.
pub(super) enum Sample {
    /// A canonical value the longhand's own row converts.
    Value(UiPropertyValue),
    /// A declaration built and range-checked here.
    Declaration(CssProperty),
}

fn sampled_declaration(shape: UiPropertyValueShape, property: UiPropertyId, value: Value) -> Option<CssProperty> {
    let value = match validated_value(value)? {
        Value::Vec4(v) => Value::Vec4(v.clamp(Vec4::ZERO, Vec4::ONE)),
        v @ Value::Color(_) => saturate_color(v),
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
                | "-webkit-text-stroke-width"
                | "outline-width" => v.max(0.),
                _ => v,
            })
        }
        value => value,
    };
    declaration(shape, property, value)
}

pub(super) fn declaration(shape: UiPropertyValueShape, property: UiPropertyId, value: Value) -> Option<CssProperty> {
    let value = validated_value(value)?;
    let data = match (shape, value) {
        (UiPropertyValueShape::Number, Value::Float(value)) => UiPropertyValueData::Number(value),
        (UiPropertyValueShape::Pixels, Value::Float(value)) => {
            UiPropertyValueData::LengthPercentage(UiLengthPercentage::px(value as f32))
        }
        (UiPropertyValueShape::Radians, Value::Float(value)) => {
            UiPropertyValueData::Angle(UiAngle::radians(value as f32))
        }
        (UiPropertyValueShape::Position, Value::Vec2(value)) => UiPropertyValueData::Position2(UiPosition2 {
            x: UiLengthPercentage::px(value.x),
            y: UiLengthPercentage::px(value.y),
        }),
        (UiPropertyValueShape::Scale, Value::Vec2(value)) => {
            return Some(CssProperty::Scale(acacia_ui_style::transform::Scale {
                x: value.x,
                y: value.y,
            }));
        }
        (UiPropertyValueShape::Color { linear: true }, Value::Vec4(value)) => {
            UiPropertyValueData::Color(acacia_ui_paint::linear_to_srgb(value.to_array()))
        }
        (UiPropertyValueShape::Color { linear: false }, Value::Color(value)) => {
            UiPropertyValueData::Color([value.r, value.g, value.b, value.a])
        }
        _ => return None,
    };
    let parsed = descriptor(property)?
        .declaration_from_value(&UiPropertyValue::new(data), &[])
        .ok()?;
    let valid = match &parsed {
        CssProperty::Opacity(v) => (0. ..=1.).contains(v),
        CssProperty::AspectRatio(Some(v)) => *v > 0.,
        CssProperty::FlexGrow(v)
        | CssProperty::FlexShrink(v)
        | CssProperty::OutlineWidth(v)
        | CssProperty::TextStrokeWidth(v) => *v >= 0.,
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
        | CssProperty::RowGap(Length::Px(v))
        | CssProperty::ColumnGap(Length::Px(v))
        | CssProperty::FontSize(Length::Px(v))
        | CssProperty::LineHeight(acacia_ui_style::LineHeight::Px(v))
        | CssProperty::TextDecorationThickness(acacia_ui_style::TextDecorationThickness::Px(v)) => *v >= 0.,
        CssProperty::BorderTopLeftRadius(r)
        | CssProperty::BorderTopRightRadius(r)
        | CssProperty::BorderBottomLeftRadius(r)
        | CssProperty::BorderBottomRightRadius(r) => match r.x {
            Length::Px(v) => v >= 0.,
            _ => true,
        },
        _ => true,
    };
    valid.then_some(parsed)
}

pub(super) fn read(
    shape: UiPropertyValueShape,
    state: &MountedUiInstance,
    element: UiElementId,
    property: UiPropertyId,
    metrics: Option<&acacia_ui_paint::UiImageMetrics>,
) -> Option<Value> {
    let index = state.resolve(element).ok()?;
    let style = state.style(index);
    let parsed = descriptor(property)?.computed_declaration(style)?;
    match shape {
        UiPropertyValueShape::Number | UiPropertyValueShape::Pixels | UiPropertyValueShape::Radians => {
            scalar(state, index, style, &parsed).map(Value::from_f32)
        }
        UiPropertyValueShape::Scale => Some(Value::Vec2(Vec2::new(style.scale.x, style.scale.y))),
        UiPropertyValueShape::Position => geometry::position(state, index, &parsed, metrics).map(Value::Vec2),
        UiPropertyValueShape::Color { linear } => {
            let color = match parsed {
                CssProperty::Color(v) | CssProperty::BackgroundColor(v) => v,
                CssProperty::Fill(v) | CssProperty::Stroke(v) => v.resolve(style.color),
                CssProperty::OutlineColor(v)
                | CssProperty::TextDecorationColor(v)
                | CssProperty::TextStrokeColor(v)
                | CssProperty::TextFillColor(v)
                | CssProperty::BorderTopColor(v)
                | CssProperty::BorderRightColor(v)
                | CssProperty::BorderBottomColor(v)
                | CssProperty::BorderLeftColor(v) => v.resolve(style.color),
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

fn scalar(state: &MountedUiInstance, index: u32, style: &ComputedStyle, parsed: &CssProperty) -> Option<f32> {
    use CssProperty::*;
    Some(match *parsed {
        Opacity(v) | FlexGrow(v) | FlexShrink(v) | OutlineWidth(v) | OutlineOffset(v) | TextStrokeWidth(v) => v,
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
        PaddingTop(v) | PaddingRight(v) | PaddingBottom(v) | PaddingLeft(v) | BorderTopWidth(v)
        | BorderRightWidth(v) | BorderBottomWidth(v) | BorderLeftWidth(v) | RowGap(v) | ColumnGap(v) => {
            geometry::length(state, index, parsed, v)?
        }
        BorderTopLeftRadius(r) | BorderTopRightRadius(r) | BorderBottomLeftRadius(r) | BorderBottomRightRadius(r) => {
            geometry::length(state, index, parsed, r.x)?
        }
        _ => return None,
    })
}
