//! Animatable value encodings and scalar/vector CSS interpolation rules.

use acacia_core::Color;
use acacia_text::TextDecorationThickness;
use acacia_value::{Length, LengthUnit, Value};
use glam::{Vec2, Vec4};

use crate::dimension::Angle;
use crate::property::registry::{self, UIInterpolation};
use crate::property::{
    AutoColor, BackgroundPosition, BackgroundPositionAxis, ColorOrCurrent, LengthPercentage, LengthPercentageAuto,
    LineHeight, SvgPaint, TextSpacing,
};
use crate::transform::{Perspective, Scale, TransformOrigin, Translate};

use super::effects::{interpolate_clip_path, interpolate_filter, interpolate_shadow};
use super::transform::interpolate_transform;
use super::{Animatable, AnimationTarget};

pub(super) const TRANSPARENT: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.0,
};

impl Animatable for i32 {
    fn to_animatable(&self) -> Option<Value> {
        Some(Value::from_f32(*self as f32))
    }

    fn with_animatable(&self, value: &Value) -> Self {
        match value {
            Value::Float(v) => v.round() as i32,
            _ => *self,
        }
    }
}

impl Animatable for f32 {
    fn to_animatable(&self) -> Option<Value> {
        self.is_finite().then(|| Value::from_f32(*self))
    }

    fn with_animatable(&self, value: &Value) -> Self {
        match value {
            Value::Float(v) => *v as f32,
            _ => *self,
        }
    }
}

/// A pair of lengths in pixels, such as `border-spacing`'s horizontal and
/// vertical spacing, each interpolated as a length.
impl Animatable for [f32; 2] {
    fn to_animatable(&self) -> Option<Value> {
        self.iter()
            .all(|length| length.is_finite())
            .then(|| Value::Vec2(Vec2::new(self[0], self[1])))
    }

    fn with_animatable(&self, value: &Value) -> Self {
        match value {
            Value::Vec2(pair) => [pair.x, pair.y],
            _ => *self,
        }
    }
}

impl Animatable for Color {
    fn to_animatable(&self) -> Option<Value> {
        // UI style animations blend resolved CSS sRGB channels directly (linear-in-sRGB),
        // so carry them as `Value::Vec4` rather than linear-light `Value::Color`.
        Some(color_to_vec4(*self))
    }

    fn with_animatable(&self, value: &Value) -> Self {
        vec4_to_color(value).unwrap_or(*self)
    }
}

impl Animatable for AutoColor {
    fn to_animatable(&self) -> Option<Value> {
        match self {
            Self::Auto => None,
            Self::Color(color) => color.to_animatable(),
        }
    }

    fn with_animatable(&self, value: &Value) -> Self {
        match vec4_to_color(value) {
            Some(color) => Self::Color(color),
            None => *self,
        }
    }
}

impl Animatable for LengthPercentage {
    fn to_animatable(&self) -> Option<Value> {
        match self {
            Self::Px(px) => Some(Value::from_f32(*px)),
            Self::Percent(pct) => Some(Value::Length(Length::percent(*pct))),
            Self::Calc(_) => None,
        }
    }

    fn with_animatable(&self, value: &Value) -> Self {
        match value {
            Value::Float(v) => Self::Px(*v as f32),
            Value::Length(len) => match len.unit {
                LengthUnit::Px => Self::Px(len.value),
                LengthUnit::Percent => Self::Percent(len.value),
            },
            _ => *self,
        }
    }
}

impl Animatable for LengthPercentageAuto {
    fn to_animatable(&self) -> Option<Value> {
        match self {
            Self::Px(px) => Some(Value::from_f32(*px)),
            Self::Percent(pct) => Some(Value::Length(Length::percent(*pct))),
            Self::Calc(_)
            | Self::Auto
            | Self::None
            | Self::MinContent
            | Self::MaxContent
            | Self::FitContent
            | Self::Content
            | Self::Stretch => None,
        }
    }

    fn with_animatable(&self, value: &Value) -> Self {
        match value {
            Value::Float(v) => Self::Px(*v as f32),
            Value::Length(len) => match len.unit {
                LengthUnit::Px => Self::Px(len.value),
                LengthUnit::Percent => Self::Percent(len.value),
            },
            _ => *self,
        }
    }
}

impl Animatable for Angle {
    fn to_animatable(&self) -> Option<Value> {
        Some(Value::from_f32(self.degrees()))
    }

    fn with_animatable(&self, value: &Value) -> Self {
        match value {
            Value::Float(v) => Self::from_degrees(*v as f32).unwrap_or(*self),
            _ => *self,
        }
    }
}

impl Animatable for Scale {
    fn to_animatable(&self) -> Option<Value> {
        Some(Value::Vec2(Vec2::new(self.x, self.y)))
    }

    fn with_animatable(&self, value: &Value) -> Self {
        match value {
            Value::Vec2(v) => Self { x: v.x, y: v.y },
            Value::Float(v) => Self {
                x: *v as f32,
                y: *v as f32,
            },
            _ => *self,
        }
    }
}

impl Animatable for Translate {
    fn to_animatable(&self) -> Option<Value> {
        pair_to_animatable(self.x, self.y)
    }

    fn with_animatable(&self, value: &Value) -> Self {
        let (x, y) = pair_with_animatable(self.x, self.y, value);
        Self { x, y }
    }
}

impl Animatable for TransformOrigin {
    fn to_animatable(&self) -> Option<Value> {
        pair_to_animatable(self.x, self.y)
    }

    fn with_animatable(&self, value: &Value) -> Self {
        let (x, y) = pair_with_animatable(self.x, self.y, value);
        Self { x, y }
    }
}

impl Animatable for Perspective {
    fn to_animatable(&self) -> Option<Value> {
        match self {
            Self::None => None,
            Self::Distance(distance) => Some(Value::from_f32(*distance)),
        }
    }

    fn with_animatable(&self, value: &Value) -> Self {
        match value {
            Value::Float(v) => Self::Distance((*v as f32).max(0.0)),
            _ => *self,
        }
    }
}

impl Animatable for LineHeight {
    fn to_animatable(&self) -> Option<Value> {
        match self {
            Self::Normal => None,
            Self::Number(v) => Some(Value::from_f32(*v)),
            Self::Px(px) => Some(Value::Length(Length::px(*px))),
            Self::Percent(pct) => Some(Value::Length(Length::percent(*pct))),
        }
    }

    fn with_animatable(&self, value: &Value) -> Self {
        match value {
            Value::Float(v) => Self::Number((*v as f32).max(0.0)),
            Value::Length(len) => match len.unit {
                LengthUnit::Px => Self::Px(len.value.max(0.0)),
                LengthUnit::Percent => Self::Percent(len.value.max(0.0)),
            },
            _ => *self,
        }
    }
}

impl Animatable for TextSpacing {
    fn to_animatable(&self) -> Option<Value> {
        Some(Value::from_f32(self.resolve()))
    }

    fn with_animatable(&self, value: &Value) -> Self {
        match value {
            Value::Float(v) => Self::Px(*v as f32),
            _ => *self,
        }
    }
}

impl Animatable for TextDecorationThickness {
    fn to_animatable(&self) -> Option<Value> {
        match self {
            Self::Auto => None,
            Self::Px(px) => Some(Value::from_f32(*px)),
        }
    }

    fn with_animatable(&self, value: &Value) -> Self {
        match value {
            Value::Float(v) => Self::Px((*v as f32).max(0.0)),
            _ => *self,
        }
    }
}

impl Animatable for BackgroundPosition {
    fn to_animatable(&self) -> Option<Value> {
        match (self.x, self.y) {
            (BackgroundPositionAxis::Offset(x), BackgroundPositionAxis::Offset(y)) => pair_to_animatable(x, y),
            (x, y) => Some(Value::List(vec![
                Value::String("bg_pos".to_owned()),
                encode_bg_axis(x)?,
                encode_bg_axis(y)?,
            ])),
        }
    }

    fn with_animatable(&self, value: &Value) -> Self {
        decode_bg_position(value).unwrap_or(*self)
    }
}

impl Animatable for Vec<BackgroundPosition> {
    fn to_animatable(&self) -> Option<Value> {
        match self.as_slice() {
            [single] => single.to_animatable(),
            list if !list.is_empty() => {
                let mut items = Vec::with_capacity(list.len() + 1);
                items.push(Value::String("bg_pos_list".to_owned()));
                for item in list {
                    items.push(item.to_animatable()?);
                }
                Some(Value::List(items))
            }
            _ => None,
        }
    }

    fn with_animatable(&self, value: &Value) -> Self {
        if let Some(list) = decode_bg_position_list(value) {
            return list;
        }
        decode_bg_position(value)
            .map(|p| vec![p])
            .unwrap_or_else(|| self.clone())
    }
}

/// Reads a `ColorOrCurrent` longhand as an animatable `Value`, resolving
/// `currentcolor` against the element's `color`.
pub(crate) fn color_or_current_read(field: ColorOrCurrent, current: Color) -> Option<Value> {
    field.resolve(current).to_animatable()
}

/// Writes an animated color `Value` into a `ColorOrCurrent` longhand.
pub(crate) fn color_or_current_write(field: &mut ColorOrCurrent, current: Color, value: &Value) {
    *field = ColorOrCurrent::Color(field.resolve(current).with_animatable(value));
}

/// Reads an `SvgPaint` longhand as an animatable `Value`, resolving `none` and
/// `currentcolor` against the element's `color`.
pub(crate) fn svg_paint_read(field: SvgPaint, current: Color) -> Option<Value> {
    field.resolve(current).to_animatable()
}

/// Writes an animated color `Value` into an `SvgPaint` longhand.
pub(crate) fn svg_paint_write(field: &mut SvgPaint, current: Color, value: &Value) {
    *field = SvgPaint::Color(field.resolve(current).with_animatable(value));
}

/// Interpolates two animated UI values according to `target`'s CSS rules.
pub fn interpolate(target: &AnimationTarget, a: &Value, b: &Value, t: f32) -> Value {
    let AnimationTarget::Longhand(id) = target else {
        return acacia_value::interpolate(a, b, t);
    };
    let kind = registry::descriptor(*id).map_or(UIInterpolation::Discrete, |d| d.interpolation());
    match kind {
        UIInterpolation::Transform => interpolate_transform(a, b, t),
        UIInterpolation::Filter => interpolate_filter(a, b, t),
        UIInterpolation::Shadow => interpolate_shadow(a, b, t),
        UIInterpolation::ClipPath => interpolate_clip_path(a, b, t),
        UIInterpolation::Vector => interpolate_vector(a, b, t),
        UIInterpolation::Discrete => step(a, b, t),
        UIInterpolation::Length | UIInterpolation::Number | UIInterpolation::Color => {
            interpolate_scalar_or_length(a, b, t)
        }
    }
}

pub(super) fn color_to_vec4(c: Color) -> Value {
    Value::Vec4(Vec4::new(c.r, c.g, c.b, c.a))
}

pub(super) fn vec4_to_color(value: &Value) -> Option<Color> {
    match value {
        Value::Vec4(v) => Some(Color {
            r: v.x,
            g: v.y,
            b: v.z,
            a: v.w,
        }),
        Value::Color(c) => Some(*c),
        _ => None,
    }
}

pub(super) fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    if t == 0.0 {
        a
    } else if t == 1.0 {
        b
    } else {
        (f64::from(a) + (f64::from(b) - f64::from(a)) * f64::from(t)) as f32
    }
}

pub(super) fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: lerp_f32(a.r, b.r, t),
        g: lerp_f32(a.g, b.g, t),
        b: lerp_f32(a.b, b.b, t),
        a: lerp_f32(a.a, b.a, t),
    }
}

pub(super) fn step<T: Clone>(a: &T, b: &T, t: f32) -> T {
    if t < 0.5 || t.is_nan() { a.clone() } else { b.clone() }
}

pub(super) fn as_f32(value: &Value) -> Option<f32> {
    match value {
        Value::Float(v) => Some(*v as f32),
        _ => None,
    }
}

pub(super) fn lerp_lp(a: LengthPercentage, b: LengthPercentage, t: f32) -> Option<LengthPercentage> {
    match (a, b) {
        (LengthPercentage::Px(a), LengthPercentage::Px(b)) => Some(LengthPercentage::Px(lerp_f32(a, b, t))),
        (LengthPercentage::Percent(a), LengthPercentage::Percent(b)) => {
            Some(LengthPercentage::Percent(lerp_f32(a, b, t)))
        }
        (LengthPercentage::Px(0.0), LengthPercentage::Percent(b)) => Some(if t == 0.0 {
            LengthPercentage::Px(0.0)
        } else {
            LengthPercentage::Percent(lerp_f32(0.0, b, t))
        }),
        (LengthPercentage::Percent(a), LengthPercentage::Px(0.0)) => Some(if t == 1.0 {
            LengthPercentage::Px(0.0)
        } else {
            LengthPercentage::Percent(lerp_f32(a, 0.0, t))
        }),
        _ => None,
    }
}

pub(super) fn decode_bg_position(value: &Value) -> Option<BackgroundPosition> {
    if let Value::List(items) = value
        && let [Value::String(tag), x_val, y_val] = items.as_slice()
        && tag == "bg_pos"
    {
        return Some(BackgroundPosition {
            x: decode_bg_axis(x_val)?,
            y: decode_bg_axis(y_val)?,
        });
    }
    let [x_val, y_val] = unpack_pair(value)?;
    let (x, y) = pair_with_animatable(
        LengthPercentage::Px(0.0),
        LengthPercentage::Px(0.0),
        &Value::List(vec![x_val, y_val]),
    );
    Some(BackgroundPosition {
        x: BackgroundPositionAxis::Offset(x),
        y: BackgroundPositionAxis::Offset(y),
    })
}

pub(super) fn interpolate_bg_axis(
    a: BackgroundPositionAxis,
    b: BackgroundPositionAxis,
    t: f32,
) -> Option<BackgroundPositionAxis> {
    match (a, b) {
        (BackgroundPositionAxis::Offset(la), BackgroundPositionAxis::Offset(lb)) => {
            lerp_lp(la, lb, t).map(BackgroundPositionAxis::Offset)
        }
        (BackgroundPositionAxis::Start(la), BackgroundPositionAxis::Start(lb)) => {
            lerp_lp(la, lb, t).map(BackgroundPositionAxis::Start)
        }
        (BackgroundPositionAxis::End(la), BackgroundPositionAxis::End(lb)) => {
            lerp_lp(la, lb, t).map(BackgroundPositionAxis::End)
        }
        (
            BackgroundPositionAxis::Start(la) | BackgroundPositionAxis::Offset(la),
            BackgroundPositionAxis::Start(lb) | BackgroundPositionAxis::Offset(lb),
        ) => lerp_lp(la, lb, t).map(BackgroundPositionAxis::Offset),
        _ => {
            let as_offset = |axis| match axis {
                BackgroundPositionAxis::Offset(lp) | BackgroundPositionAxis::Start(lp) => Some(lp),
                BackgroundPositionAxis::End(LengthPercentage::Percent(p)) => Some(LengthPercentage::Percent(100.0 - p)),
                BackgroundPositionAxis::End(LengthPercentage::Px(0.0)) => Some(LengthPercentage::Percent(100.0)),
                BackgroundPositionAxis::End(_) => None,
            };
            lerp_lp(as_offset(a)?, as_offset(b)?, t).map(BackgroundPositionAxis::Offset)
        }
    }
}

fn interpolate_scalar_or_length(a: &Value, b: &Value, t: f32) -> Value {
    match (a, b) {
        (Value::Float(va), Value::Length(lb)) if *va == 0.0 => {
            if t == 0.0 {
                Value::Float(0.0)
            } else {
                Value::Length(Length::new(lerp_f32(0.0, lb.value, t), lb.unit))
            }
        }
        (Value::Length(la), Value::Float(vb)) if *vb == 0.0 => {
            if t == 1.0 {
                Value::Float(0.0)
            } else {
                Value::Length(Length::new(lerp_f32(la.value, 0.0, t), la.unit))
            }
        }
        _ => acacia_value::interpolate(a, b, t),
    }
}

fn pair_to_animatable(x: LengthPercentage, y: LengthPercentage) -> Option<Value> {
    if let (LengthPercentage::Px(px), LengthPercentage::Px(py)) = (x, y) {
        return Some(Value::Vec2(Vec2::new(px, py)));
    }
    Some(Value::List(vec![x.to_animatable()?, y.to_animatable()?]))
}

fn pair_with_animatable(
    x: LengthPercentage,
    y: LengthPercentage,
    value: &Value,
) -> (LengthPercentage, LengthPercentage) {
    match value {
        Value::Vec2(v) => (LengthPercentage::Px(v.x), LengthPercentage::Px(v.y)),
        Value::List(items) if items.len() == 2 => (x.with_animatable(&items[0]), y.with_animatable(&items[1])),
        _ => (x, y),
    }
}

fn unpack_pair(value: &Value) -> Option<[Value; 2]> {
    match value {
        Value::Vec2(v) => Some([Value::from_f32(v.x), Value::from_f32(v.y)]),
        Value::List(items) if items.len() == 2 => Some([items[0].clone(), items[1].clone()]),
        _ => None,
    }
}

fn pack_pair(x: Value, y: Value) -> Value {
    if let (Value::Float(vx), Value::Float(vy)) = (&x, &y) {
        Value::Vec2(Vec2::new(*vx as f32, *vy as f32))
    } else {
        Value::List(vec![x, y])
    }
}

fn encode_bg_axis(axis: BackgroundPositionAxis) -> Option<Value> {
    let (tag, lp) = match axis {
        BackgroundPositionAxis::Offset(lp) => ("offset", lp),
        BackgroundPositionAxis::Start(lp) => ("start", lp),
        BackgroundPositionAxis::End(lp) => ("end", lp),
    };
    Some(Value::List(vec![Value::String(tag.to_owned()), lp.to_animatable()?]))
}

fn decode_bg_axis(value: &Value) -> Option<BackgroundPositionAxis> {
    let Value::List(items) = value else {
        return None;
    };
    let [Value::String(tag), raw] = items.as_slice() else {
        return None;
    };
    let lp = LengthPercentage::Px(0.0).with_animatable(raw);
    match tag.as_str() {
        "offset" => Some(BackgroundPositionAxis::Offset(lp)),
        "start" => Some(BackgroundPositionAxis::Start(lp)),
        "end" => Some(BackgroundPositionAxis::End(lp)),
        _ => None,
    }
}

fn is_bg_tagged(v: &Value) -> bool {
    matches!(
        v,
        Value::List(items) if matches!(items.first(), Some(Value::String(tag)) if tag == "bg_pos")
    )
}

fn is_bg_list_tagged(v: &Value) -> bool {
    matches!(
        v,
        Value::List(items) if matches!(items.first(), Some(Value::String(tag)) if tag == "bg_pos_list")
    )
}

fn decode_bg_position_list(v: &Value) -> Option<Vec<BackgroundPosition>> {
    let Value::List(items) = v else {
        return decode_bg_position(v).map(|p| vec![p]);
    };
    if matches!(items.first(), Some(Value::String(tag)) if tag == "bg_pos_list") {
        items[1..].iter().map(decode_bg_position).collect()
    } else {
        decode_bg_position(v).map(|p| vec![p])
    }
}

fn interpolate_bg_positions(pa: BackgroundPosition, pb: BackgroundPosition, t: f32) -> Option<BackgroundPosition> {
    let x = interpolate_bg_axis(pa.x, pb.x, t)?;
    let y = interpolate_bg_axis(pa.y, pb.y, t)?;
    Some(BackgroundPosition { x, y })
}

fn interpolate_vector(a: &Value, b: &Value, t: f32) -> Value {
    if is_bg_list_tagged(a) || is_bg_list_tagged(b) {
        if let (Some(la), Some(lb)) = (decode_bg_position_list(a), decode_bg_position_list(b))
            && la.len() == lb.len()
            && !la.is_empty()
            && let Some(interpolated) = la
                .iter()
                .zip(lb.iter())
                .map(|(&pa, &pb)| interpolate_bg_positions(pa, pb, t))
                .collect::<Option<Vec<_>>>()
            && let Some(encoded) = interpolated.to_animatable()
        {
            return encoded;
        }
        return step(a, b, t);
    }
    if is_bg_tagged(a) || is_bg_tagged(b) {
        if let (Some(pa), Some(pb)) = (decode_bg_position(a), decode_bg_position(b))
            && let Some(pos) = interpolate_bg_positions(pa, pb, t)
            && let Some(encoded) = pos.to_animatable()
        {
            return encoded;
        }
        return step(a, b, t);
    }
    if let (Some([ax, ay]), Some([bx, by])) = (unpack_pair(a), unpack_pair(b)) {
        return pack_pair(
            interpolate_scalar_or_length(&ax, &bx, t),
            interpolate_scalar_or_length(&ay, &by, t),
        );
    }
    acacia_value::interpolate(a, b, t)
}
