use super::{FromStyleValue, TypedValue, WrittenInPlace, axis, write_one_layer};
use crate::dimension::Angle;
use crate::property::*;
use crate::transform::{TransformList, TransformOp};
use acacia_curve::Ease;
use acacia_ui_api::*;

mod paint;
mod tracks;

pub(super) fn resolve<'a>(data: UiPropertyValueData, arena: &'a [u8]) -> Option<TypedValue<'a>> {
    Some(match data {
        UiPropertyValueData::Angle(angle) => TypedValue::Angle(Angle::from_radians(angle.radians)?),
        UiPropertyValueData::Duration(duration) => TypedValue::Duration(finite(duration.seconds)?),
        UiPropertyValueData::TrackList(reference) => TypedValue::Tracks(tracks::resolve(reference, arena)?),
        UiPropertyValueData::TransformList(reference) => TypedValue::Transforms(TransformList::new(
            list(arena, reference.operations)?
                .into_iter()
                .map(|op| {
                    Some(match op.data().ok()? {
                        UiTransformOpData::Translate(position) => {
                            TransformOp::Translate(axis(position.x)?, axis(position.y)?)
                        }
                        UiTransformOpData::Scale(scale) => TransformOp::Scale(finite(scale.x)?, finite(scale.y)?),
                        UiTransformOpData::Rotate(radians) => TransformOp::Rotate(Angle::from_radians(radians)?),
                        UiTransformOpData::TranslateZ(distance) => TransformOp::TranslateZ(finite(distance)?),
                        UiTransformOpData::Scale3d(scale) => {
                            TransformOp::Scale3d(finite(scale.x)?, finite(scale.y)?, finite(scale.z)?)
                        }
                        UiTransformOpData::Rotate3d(rotation) => TransformOp::Rotate3d(
                            [finite(rotation.x)?, finite(rotation.y)?, finite(rotation.z)?],
                            Angle::from_radians(rotation.radians)?,
                        ),
                        UiTransformOpData::Perspective(distance) => TransformOp::Perspective(nonnegative(distance)?),
                        UiTransformOpData::Matrix3d(matrix) => {
                            let columns = [matrix.column0, matrix.column1, matrix.column2, matrix.column3];
                            let entries: [f32; 16] = std::array::from_fn(|index| columns[index / 4][index % 4]);
                            entries.iter().all(|entry| entry.is_finite()).then_some(())?;
                            TransformOp::Matrix3d(entries)
                        }
                    })
                })
                .collect::<Option<_>>()?,
        )),
        UiPropertyValueData::FilterList(reference) => TypedValue::Filters(FilterList::new(
            list(arena, reference.items)?
                .into_iter()
                .map(|item| {
                    Some(match item.data().ok()? {
                        UiFilterItemData::Blur(radius) => FilterOp::Blur(nonnegative(pixels(radius)?)?),
                        UiFilterItemData::Brightness(value) => FilterOp::Brightness(nonnegative(value)?),
                        UiFilterItemData::Contrast(value) => FilterOp::Contrast(nonnegative(value)?),
                        UiFilterItemData::Grayscale(value) => FilterOp::Grayscale(nonnegative(value)?.min(1.0)),
                        UiFilterItemData::Opacity(value) => FilterOp::Opacity(nonnegative(value)?.min(1.0)),
                        UiFilterItemData::Saturate(value) => FilterOp::Saturate(nonnegative(value)?),
                        UiFilterItemData::Sepia(value) => FilterOp::Sepia(nonnegative(value)?.min(1.0)),
                        UiFilterItemData::Invert(value) => FilterOp::Invert(nonnegative(value)?.min(1.0)),
                        UiFilterItemData::HueRotate(radians) => FilterOp::HueRotate(Angle::from_radians(radians)?),
                        UiFilterItemData::DropShadow(shadow) => FilterOp::DropShadow(paint::drop_shadow(shadow)?),
                    })
                })
                .collect::<Option<_>>()?,
        )),
        UiPropertyValueData::TimingFunctionList(reference) => {
            TypedValue::Timings(list(arena, reference)?.into_iter().map(timing).collect::<Option<_>>()?)
        }
        UiPropertyValueData::PropertyIdList(reference) => TypedValue::Properties(
            list(arena, reference)?
                .into_iter()
                .map(|id| {
                    crate::property::registry::descriptor(id)
                        .map(|_| crate::transition::TransitionTarget::Longhands(vec![id]))
                })
                .collect::<Option<_>>()?,
        ),
        UiPropertyValueData::AnimationNameList(reference) => TypedValue::AnimationNames(
            list(arena, reference)?
                .into_iter()
                .map(|name| {
                    let name = string(arena, name)?;
                    Some((!name.is_empty()).then(|| name.to_owned()))
                })
                .collect::<Option<_>>()?,
        ),
        UiPropertyValueData::ShadowList(reference) => TypedValue::Shadows(
            list(arena, reference)?
                .into_iter()
                .map(paint::shadow)
                .collect::<Option<_>>()?,
        ),
        UiPropertyValueData::Gradient(gradient) => TypedValue::Gradient(paint::gradient(gradient, arena)?),
        UiPropertyValueData::ClipPath(clip) => TypedValue::Clip(paint::clip(clip, arena)?),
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
        || !reference.offset().is_multiple_of(T::ABI_ALIGN)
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

fn timing(value: UiEase) -> Option<Ease> {
    Ease::try_from(value).ok()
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
    ClipPath => Clip, Vec<BoxShadow> => Shadows, Vec<Ease> => Timings,
    Vec<crate::transition::TransitionTarget> => Properties, Vec<Option<String>> => AnimationNames,
);

/// A text shadow travels as a shadow list of at most one shadow: no spread,
/// never inset, and a blur that is not negative. Any other list is one the
/// grammar would have refused.
impl FromStyleValue for TextShadow {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        let TypedValue::Shadows(shadows) = value else {
            return None;
        };
        match shadows.as_slice() {
            [] => Some(Self::None),
            [shadow] if shadow.blur_radius >= 0.0 && shadow.spread_radius == 0.0 && !shadow.inset => {
                Some(Self::Offset {
                    x: shadow.offset_x,
                    y: shadow.offset_y,
                    blur: shadow.blur_radius,
                    color: shadow.color,
                })
            }
            _ => None,
        }
    }
}

impl FromStyleValue for Vec<f32> {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            TypedValue::Duration(value) => Some(vec![*value]),
            _ => None,
        }
    }
}
