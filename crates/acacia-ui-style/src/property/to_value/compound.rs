//! Laying a typed value out as the record a message carries.
//!
//! Everything here undoes one arm of the resolution in
//! [`crate::property::from_value`]: a list goes into the arena and the value
//! keeps the reference, a structured payload becomes its fixed record.

use acacia_ui_api::*;

use super::{ToStyleValue, UiValueArena, length};
use crate::dimension::Angle;
use crate::property::from_value::TypedValue;
use crate::property::*;
use crate::transform::{TransformList, TransformOp};
use crate::transition::TransitionTarget;

mod paint;
mod tracks;

impl TypedValue<'_> {
    /// This value as the record a message carries, with everything it refers
    /// to pushed into `out`.
    ///
    /// `None` for the few payloads the records cannot hold: a gradient aimed
    /// at a corner, a shape radius measured to a side, a transition entry that
    /// names more than one longhand.
    pub(crate) fn write(&self, out: &mut impl UiValueArena) -> Option<UiPropertyValue> {
        use UiPropertyValueData as Data;
        Some(UiPropertyValue::new(match self {
            Self::Keyword(keyword) => Data::Keyword(*keyword),
            Self::Integer(value) => Data::Integer(*value),
            Self::Number(value) => Data::Number(*value),
            Self::Length(value) => Data::LengthPercentage(*value),
            Self::Color(value) => Data::Color(*value),
            Self::Position(value) => Data::Position2(*value),
            Self::Text(text) => Data::String(out.push_str(text)),
            Self::Angle(angle) => Data::Angle(UiAngle {
                radians: angle.radians(),
            }),
            Self::Duration(seconds) => Data::Duration(UiDuration { seconds: *seconds }),
            Self::Tracks(components) => {
                Data::TrackList(out.push_slice(&tracks::flatten(components)))
            }
            Self::Transforms(list) => {
                let operations: Vec<_> = list.ops().iter().copied().map(transform).collect();
                Data::TransformList(UiTransformList {
                    operations: out.push_slice(&operations),
                })
            }
            Self::Filters(list) => {
                let items: Vec<_> = list.ops().iter().copied().map(filter).collect();
                Data::FilterList(UiFilterList {
                    items: out.push_slice(&items),
                })
            }
            Self::Timings(timings) => {
                let timings: Vec<_> = timings.iter().map(timing).collect();
                Data::TimingFunctionList(out.push_slice(&timings))
            }
            Self::Properties(targets) => {
                let ids = targets
                    .iter()
                    .map(|target| match target {
                        TransitionTarget::Longhands(ids) if ids.len() == 1 => Some(ids[0]),
                        _ => None,
                    })
                    .collect::<Option<Vec<_>>>()?;
                Data::PropertyIdList(out.push_slice(&ids))
            }
            Self::AnimationNames(names) => {
                let names: Vec<_> = names
                    .iter()
                    .map(|name| out.push_str(name.as_deref().unwrap_or("")))
                    .collect();
                Data::AnimationNameList(out.push_slice(&names))
            }
            Self::Shadows(shadows) => {
                let shadows: Vec<_> = shadows.iter().map(paint::shadow).collect();
                Data::ShadowList(out.push_slice(&shadows))
            }
            Self::Gradient(gradient) => Data::Gradient(paint::gradient(gradient, out)?),
            Self::Clip(clip) => Data::ClipPath(paint::clip(clip, out)?),
        }))
    }
}

fn transform(op: TransformOp) -> UiTransformOp {
    UiTransformOp::new(match op {
        TransformOp::Translate(x, y) => UiTransformOpData::Translate(UiPosition2 {
            x: length(x),
            y: length(y),
        }),
        TransformOp::Scale(x, y) => UiTransformOpData::Scale(UiTransformScale { x, y }),
        TransformOp::Rotate(angle) => UiTransformOpData::Rotate(angle.radians()),
        TransformOp::TranslateZ(distance) => UiTransformOpData::TranslateZ(distance),
        TransformOp::Scale3d(x, y, z) => UiTransformOpData::Scale3d(UiTransformScale3d { x, y, z }),
        TransformOp::Rotate3d([x, y, z], angle) => {
            UiTransformOpData::Rotate3d(UiTransformRotation3d {
                x,
                y,
                z,
                radians: angle.radians(),
            })
        }
        TransformOp::Perspective(distance) => UiTransformOpData::Perspective(distance),
        TransformOp::Matrix3d(m) => UiTransformOpData::Matrix3d(UiTransformMatrix3d {
            column0: [m[0], m[1], m[2], m[3]],
            column1: [m[4], m[5], m[6], m[7]],
            column2: [m[8], m[9], m[10], m[11]],
            column3: [m[12], m[13], m[14], m[15]],
        }),
    })
}

fn filter(op: FilterOp) -> UiFilterItem {
    UiFilterItem::new(match op {
        FilterOp::Blur(radius) => UiFilterItemData::Blur(UiLengthPercentage::px(radius)),
        FilterOp::Brightness(value) => UiFilterItemData::Brightness(value),
        FilterOp::Contrast(value) => UiFilterItemData::Contrast(value),
        FilterOp::Grayscale(value) => UiFilterItemData::Grayscale(value),
        FilterOp::Opacity(value) => UiFilterItemData::Opacity(value),
        FilterOp::Saturate(value) => UiFilterItemData::Saturate(value),
        FilterOp::DropShadow(shadow) => UiFilterItemData::DropShadow(paint::drop_shadow(shadow)),
    })
}

fn timing(value: &TimingFunction) -> UiTimingFunction {
    UiTimingFunction::new(match *value {
        TimingFunction::Linear => UiTimingFunctionData::Linear,
        TimingFunction::Ease => UiTimingFunctionData::Ease,
        TimingFunction::EaseIn => UiTimingFunctionData::EaseIn,
        TimingFunction::EaseOut => UiTimingFunctionData::EaseOut,
        TimingFunction::EaseInOut => UiTimingFunctionData::EaseInOut,
        TimingFunction::CubicBezier(curve) => UiTimingFunctionData::CubicBezier(UiCubicBezier {
            x1: curve.x1,
            y1: curve.y1,
            x2: curve.x2,
            y2: curve.y2,
        }),
        TimingFunction::Steps(steps) => UiTimingFunctionData::Steps(UiSteps {
            count: steps.count,
            position: match steps.position {
                StepPosition::JumpStart => UiStepPosition::JumpStart,
                StepPosition::JumpEnd => UiStepPosition::JumpEnd,
                StepPosition::JumpNone => UiStepPosition::JumpNone,
                StepPosition::JumpBoth => UiStepPosition::JumpBoth,
            },
        }),
    })
}

macro_rules! convert {
    ($($ty:ty => $variant:ident),+ $(,)?) => { $(
        impl ToStyleValue for $ty {
            fn to_typed_value(&self) -> Option<TypedValue<'_>> {
                Some(TypedValue::$variant(self.clone()))
            }
        }
    )+ };
}
convert!(
    Angle => Angle, TransformList => Transforms, FilterList => Filters,
    ClipPath => Clip, Vec<BoxShadow> => Shadows, Vec<TimingFunction> => Timings,
    Vec<TransitionTarget> => Properties, Vec<Option<String>> => AnimationNames,
);

/// A text shadow is a shadow list holding nothing or one unspread shadow.
impl ToStyleValue for TextShadow {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        Some(TypedValue::Shadows(match *self {
            Self::None => Vec::new(),
            Self::Offset { x, y, blur, color } => vec![BoxShadow {
                offset_x: x,
                offset_y: y,
                blur_radius: blur,
                spread_radius: 0.0,
                color,
                inset: false,
            }],
        }))
    }
}

/// One duration is a value; a list of several has no typed form.
impl ToStyleValue for Vec<f32> {
    fn to_typed_value(&self) -> Option<TypedValue<'_>> {
        match self.as_slice() {
            [seconds] => Some(TypedValue::Duration(*seconds)),
            _ => None,
        }
    }
}
