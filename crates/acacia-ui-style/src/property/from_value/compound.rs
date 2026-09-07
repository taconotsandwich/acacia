use super::{axis, FromStyleValue, TypedValue};
use crate::dimension::Angle;
use crate::property::*;
use crate::transform::{TransformList, TransformOp};
use acacia_ui_api::*;

mod paint;

pub(super) fn resolve<'a>(data: UiStyleValueData, arena: &'a [u8]) -> Option<TypedValue<'a>> {
    Some(match data {
        UiStyleValueData::Angle(angle) => TypedValue::Angle(Angle::from_radians(angle.radians)?),
        UiStyleValueData::Duration(duration) => TypedValue::Duration(finite(duration.seconds)?),
        UiStyleValueData::TrackList(reference) => TypedValue::Tracks(
            list(arena, reference)?
                .into_iter()
                .map(track)
                .collect::<Option<_>>()?,
        ),
        UiStyleValueData::TransformList(reference) => TypedValue::Transforms(TransformList::new(
            list(arena, reference.operations)?
                .into_iter()
                .map(|op| {
                    Some(match op.data().ok()? {
                        UiTransformOpData::Translate(position) => {
                            TransformOp::Translate(axis(position.x)?, axis(position.y)?)
                        }
                        UiTransformOpData::Scale(scale) => {
                            TransformOp::Scale(finite(scale.x)?, finite(scale.y)?)
                        }
                        UiTransformOpData::Rotate(radians) => {
                            TransformOp::Rotate(Angle::from_radians(radians)?)
                        }
                    })
                })
                .collect::<Option<_>>()?,
        )),
        UiStyleValueData::FilterList(reference) => TypedValue::Filters(FilterList::new(
            list(arena, reference.items)?
                .into_iter()
                .map(|item| {
                    Some(match item.data().ok()? {
                        UiFilterItemData::Blur(radius) => {
                            FilterOp::Blur(nonnegative(pixels(radius)?)?)
                        }
                        UiFilterItemData::Brightness(value) => {
                            FilterOp::Brightness(nonnegative(value)?)
                        }
                        UiFilterItemData::Contrast(value) => {
                            FilterOp::Contrast(nonnegative(value)?)
                        }
                        UiFilterItemData::Grayscale(value) => {
                            FilterOp::Grayscale(nonnegative(value)?.min(1.0))
                        }
                        UiFilterItemData::Opacity(value) => {
                            FilterOp::Opacity(nonnegative(value)?.min(1.0))
                        }
                        UiFilterItemData::Saturate(value) => {
                            FilterOp::Saturate(nonnegative(value)?)
                        }
                    })
                })
                .collect::<Option<_>>()?,
        )),
        UiStyleValueData::TimingFunctionList(reference) => TypedValue::Timings(
            list(arena, reference)?
                .into_iter()
                .map(timing)
                .collect::<Option<_>>()?,
        ),
        UiStyleValueData::PropertyIdList(reference) => TypedValue::Properties(
            list(arena, reference)?
                .into_iter()
                .map(|id| {
                    crate::property::registry::descriptor(id)
                        .map(|_| crate::transition::TransitionTarget::Longhands(vec![id]))
                })
                .collect::<Option<_>>()?,
        ),
        UiStyleValueData::AnimationNameList(reference) => TypedValue::AnimationNames(
            list(arena, reference)?
                .into_iter()
                .map(|name| {
                    let name = string(arena, name)?;
                    Some((!name.is_empty()).then(|| name.to_owned()))
                })
                .collect::<Option<_>>()?,
        ),
        UiStyleValueData::ShadowList(reference) => TypedValue::Shadows(
            list(arena, reference)?
                .into_iter()
                .map(paint::shadow)
                .collect::<Option<_>>()?,
        ),
        UiStyleValueData::Gradient(gradient) => {
            TypedValue::Gradient(paint::gradient(gradient, arena)?)
        }
        UiStyleValueData::ClipPath(clip) => TypedValue::Clip(paint::clip(clip, arena)?),
        _ => return None,
    })
}

fn finite(value: f32) -> Option<f32> {
    value.is_finite().then_some(value)
}
fn nonnegative(value: f32) -> Option<f32> {
    (value.is_finite() && value >= 0.0).then_some(value)
}
fn pixels(value: UiLengthPercentage) -> Option<f32> {
    match axis(value)? {
        LengthPercentage::Px(value) => Some(value),
        _ => None,
    }
}
fn string(arena: &[u8], reference: UiStringRef) -> Option<&str> {
    if reference.byte_len == 0 && reference.offset != 0 {
        return None;
    }
    let end = reference.offset.checked_add(reference.byte_len)?;
    std::str::from_utf8(arena.get(reference.offset as usize..end as usize)?).ok()
}
fn list<T: AbiType>(arena: &[u8], reference: UiSliceRef<T>) -> Option<Vec<T>> {
    if reference.count() > UI_ABI_MAX_LIST_COUNT
        || reference.offset() % T::ABI_ALIGN != 0
        || (reference.count() == 0 && reference.offset() != 0)
    {
        return None;
    }
    let start = reference.offset() as usize;
    let end = start.checked_add(reference.byte_len().ok()? as usize)?;
    arena
        .get(start..end)?
        .chunks_exact(T::ABI_SIZE as usize)
        .map(|bytes| T::abi_read(bytes).ok())
        .collect()
}

fn track(value: UiTrack) -> Option<TrackSize> {
    Some(match value.kind {
        UiTrackKind::Auto => TrackSize::Auto,
        UiTrackKind::MinContent => TrackSize::MinContent,
        UiTrackKind::MaxContent => TrackSize::MaxContent,
        UiTrackKind::Length => match axis(value.value)? {
            LengthPercentage::Px(value) => TrackSize::Px(nonnegative(value)?),
            LengthPercentage::Percent(value) => TrackSize::Percent(nonnegative(value)?),
        },
        UiTrackKind::Fraction => TrackSize::Fr(nonnegative(value.scalar)?),
        _ => return None,
    })
}

fn timing(value: UiTimingFunction) -> Option<TimingFunction> {
    Some(match value.data().ok()? {
        UiTimingFunctionData::Linear => TimingFunction::Linear,
        UiTimingFunctionData::Ease => TimingFunction::Ease,
        UiTimingFunctionData::EaseIn => TimingFunction::EaseIn,
        UiTimingFunctionData::EaseOut => TimingFunction::EaseOut,
        UiTimingFunctionData::EaseInOut => TimingFunction::EaseInOut,
        UiTimingFunctionData::CubicBezier(curve) => {
            if !(0.0..=1.0).contains(&curve.x1) || !(0.0..=1.0).contains(&curve.x2) {
                return None;
            }
            TimingFunction::CubicBezier(CubicBezier {
                x1: curve.x1,
                y1: finite(curve.y1)?,
                x2: curve.x2,
                y2: finite(curve.y2)?,
            })
        }
        UiTimingFunctionData::Steps(steps) => {
            if steps.count == 0 || (steps.position == UiStepPosition::JumpNone && steps.count < 2) {
                return None;
            }
            TimingFunction::Steps(Steps {
                count: steps.count,
                position: match steps.position {
                    UiStepPosition::JumpStart => StepPosition::JumpStart,
                    UiStepPosition::JumpEnd => StepPosition::JumpEnd,
                    UiStepPosition::JumpNone => StepPosition::JumpNone,
                    UiStepPosition::JumpBoth => StepPosition::JumpBoth,
                },
            })
        }
    })
}

macro_rules! convert {
    ($($ty:ty => $variant:ident),+ $(,)?) => { $(
        impl FromStyleValue for $ty {
            fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
                match value { TypedValue::$variant(value) => Some(value.clone()), _ => None }
            }
        }
    )+ };
}
convert!(
    Angle => Angle, TransformList => Transforms, FilterList => Filters,
    ClipPath => Clip, Vec<BoxShadow> => Shadows, Vec<TimingFunction> => Timings,
    Vec<crate::transition::TransitionTarget> => Properties, Vec<Option<String>> => AnimationNames,
);

impl FromStyleValue for Vec<f32> {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            TypedValue::Duration(value) => Some(vec![*value]),
            _ => None,
        }
    }
}
