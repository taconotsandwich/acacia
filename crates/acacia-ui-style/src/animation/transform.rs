//! Transform list animatable encoding and CSS transform interpolation.

use acacia_core::Vector3;
use acacia_value::Value;
use glam::Vec3;

use crate::dimension::Angle;
use crate::property::LengthPercentage;
use crate::transform::{TransformList, TransformOp};

use super::Animatable;
use super::values::{as_f32, lerp_f32, lerp_lp, step};

impl Animatable for TransformList {
    fn to_animatable(&self) -> Option<Value> {
        let mut encoded = Vec::with_capacity(self.ops().len());
        for &op in self.ops() {
            encoded.push(encode_transform_op(op)?);
        }
        Some(Value::List(encoded))
    }

    fn with_animatable(&self, value: &Value) -> Self {
        decode_transform_list(value).unwrap_or_else(|| self.clone())
    }
}

pub(crate) fn interpolate_transform(a: &Value, b: &Value, t: f32) -> Value {
    if t == 0.0 {
        return a.clone();
    }
    if t == 1.0 {
        return b.clone();
    }
    let (Some(la), Some(lb)) = (decode_transform_list(a), decode_transform_list(b)) else {
        return step(a, b, t);
    };
    let (ops_a, ops_b) = (la.ops(), lb.ops());
    if ops_a.is_empty() && ops_b.is_empty() {
        return Value::List(Vec::new());
    }
    let paired = if ops_a.is_empty() {
        ops_b
            .iter()
            .map(|&op| identity_transform_op(op).and_then(|id| interpolate_transform_op(id, op, t)))
            .collect::<Option<Vec<_>>>()
    } else if ops_b.is_empty() {
        ops_a
            .iter()
            .map(|&op| identity_transform_op(op).and_then(|id| interpolate_transform_op(op, id, t)))
            .collect::<Option<Vec<_>>>()
    } else if ops_a.len() == ops_b.len() {
        ops_a
            .iter()
            .zip(ops_b.iter())
            .map(|(&op_a, &op_b)| interpolate_transform_op(op_a, op_b, t))
            .collect::<Option<Vec<_>>>()
    } else {
        None
    };
    if let Some(ops) = paired
        && let Some(encoded) = TransformList::new(ops).to_animatable()
    {
        return encoded;
    }
    if !has_nonzero_percent(ops_a)
        && !has_nonzero_percent(ops_b)
        && let Some(matrix) = la.matrix([0.0, 0.0]).interpolate(lb.matrix([0.0, 0.0]), t)
        && let Some(encoded) = TransformList::new(vec![TransformOp::Matrix3d(matrix.matrix())]).to_animatable()
    {
        return encoded;
    }
    step(a, b, t)
}

fn encode_transform_op(op: TransformOp) -> Option<Value> {
    Some(match op {
        TransformOp::Translate(x, y) => Value::List(vec![
            Value::String("translate".to_owned()),
            x.to_animatable()?,
            y.to_animatable()?,
        ]),
        TransformOp::Scale(x, y) => Value::List(vec![
            Value::String("scale".to_owned()),
            Value::from_f32(x),
            Value::from_f32(y),
        ]),
        TransformOp::Rotate(angle) => Value::List(vec![
            Value::String("rotate".to_owned()),
            Value::from_f32(angle.degrees()),
        ]),
        TransformOp::TranslateZ(z) => Value::List(vec![Value::String("translate_z".to_owned()), Value::from_f32(z)]),
        TransformOp::Scale3d(x, y, z) => Value::List(vec![
            Value::String("scale_3d".to_owned()),
            Value::from_f32(x),
            Value::from_f32(y),
            Value::from_f32(z),
        ]),
        TransformOp::Rotate3d(axis, angle) => Value::List(vec![
            Value::String("rotate_3d".to_owned()),
            Value::Vec3(Vector3::from_array(axis)),
            Value::from_f32(angle.degrees()),
        ]),
        TransformOp::Perspective(d) => Value::List(vec![Value::String("perspective".to_owned()), Value::from_f32(d)]),
        TransformOp::Matrix3d(m) => {
            let mut items = Vec::with_capacity(17);
            items.push(Value::String("matrix3d".to_owned()));
            items.extend(m.into_iter().map(Value::from_f32));
            Value::List(items)
        }
    })
}

fn decode_transform_op(value: &Value) -> Option<TransformOp> {
    let Value::List(items) = value else {
        return None;
    };
    let Value::String(tag) = items.first()? else {
        return None;
    };
    match (tag.as_str(), items.as_slice()) {
        ("translate", [_, x, y]) => Some(TransformOp::Translate(
            LengthPercentage::Px(0.0).with_animatable(x),
            LengthPercentage::Px(0.0).with_animatable(y),
        )),
        ("scale", [_, x, y]) => Some(TransformOp::Scale(as_f32(x)?, as_f32(y)?)),
        ("rotate", [_, deg]) => Some(TransformOp::Rotate(Angle::from_degrees(as_f32(deg)?)?)),
        ("translate_z", [_, z]) => Some(TransformOp::TranslateZ(as_f32(z)?)),
        ("scale_3d", [_, x, y, z]) => Some(TransformOp::Scale3d(as_f32(x)?, as_f32(y)?, as_f32(z)?)),
        ("rotate_3d", [_, Value::Vec3(axis), deg]) => Some(TransformOp::Rotate3d(
            axis.to_array(),
            Angle::from_degrees(as_f32(deg)?)?,
        )),
        ("perspective", [_, d]) => Some(TransformOp::Perspective(as_f32(d)?)),
        ("matrix3d", vals) if vals.len() == 17 => {
            let mut matrix = [0.0_f32; 16];
            for (slot, val) in matrix.iter_mut().zip(&vals[1..]) {
                *slot = as_f32(val)?;
            }
            Some(TransformOp::Matrix3d(matrix))
        }
        _ => None,
    }
}

fn decode_transform_list(value: &Value) -> Option<TransformList> {
    let Value::List(items) = value else {
        return None;
    };
    let mut ops = Vec::with_capacity(items.len());
    for item in items {
        ops.push(decode_transform_op(item)?);
    }
    Some(TransformList::new(ops))
}

fn zero_lp_like(lp: LengthPercentage) -> LengthPercentage {
    match lp {
        LengthPercentage::Percent(_) => LengthPercentage::Percent(0.0),
        LengthPercentage::Px(_) | LengthPercentage::Calc(_) => LengthPercentage::Px(0.0),
    }
}

fn identity_transform_op(op: TransformOp) -> Option<TransformOp> {
    match op {
        TransformOp::Translate(x, y) => Some(TransformOp::Translate(zero_lp_like(x), zero_lp_like(y))),
        TransformOp::Scale(_, _) => Some(TransformOp::Scale(1.0, 1.0)),
        TransformOp::Rotate(_) => Some(TransformOp::Rotate(Angle::ZERO)),
        TransformOp::TranslateZ(_) => Some(TransformOp::TranslateZ(0.0)),
        TransformOp::Scale3d(_, _, _) => Some(TransformOp::Scale3d(1.0, 1.0, 1.0)),
        TransformOp::Rotate3d(axis, _) => Some(TransformOp::Rotate3d(axis, Angle::ZERO)),
        TransformOp::Perspective(_) | TransformOp::Matrix3d(_) => None,
    }
}

fn normalized_axis(axis: [f32; 3]) -> Option<Vec3> {
    let v = Vec3::from_array(axis);
    let len = v.length();
    (len > 1e-6).then(|| v / len)
}

fn interpolate_transform_op(a: TransformOp, b: TransformOp, t: f32) -> Option<TransformOp> {
    match (a, b) {
        (TransformOp::Translate(x1, y1), TransformOp::Translate(x2, y2)) => {
            Some(TransformOp::Translate(lerp_lp(x1, x2, t)?, lerp_lp(y1, y2, t)?))
        }
        (TransformOp::TranslateZ(z1), TransformOp::TranslateZ(z2)) => {
            Some(TransformOp::TranslateZ(lerp_f32(z1, z2, t)))
        }
        (TransformOp::Scale(x1, y1), TransformOp::Scale(x2, y2)) => {
            Some(TransformOp::Scale(lerp_f32(x1, x2, t), lerp_f32(y1, y2, t)))
        }
        (TransformOp::Scale3d(x1, y1, z1), TransformOp::Scale3d(x2, y2, z2)) => Some(TransformOp::Scale3d(
            lerp_f32(x1, x2, t),
            lerp_f32(y1, y2, t),
            lerp_f32(z1, z2, t),
        )),
        (TransformOp::Scale(x1, y1), TransformOp::Scale3d(x2, y2, z2)) => Some(TransformOp::Scale3d(
            lerp_f32(x1, x2, t),
            lerp_f32(y1, y2, t),
            lerp_f32(1.0, z2, t),
        )),
        (TransformOp::Scale3d(x1, y1, z1), TransformOp::Scale(x2, y2)) => Some(TransformOp::Scale3d(
            lerp_f32(x1, x2, t),
            lerp_f32(y1, y2, t),
            lerp_f32(z1, 1.0, t),
        )),
        (TransformOp::Rotate(a1), TransformOp::Rotate(a2)) => Some(TransformOp::Rotate(Angle::from_degrees(
            lerp_f32(a1.degrees(), a2.degrees(), t),
        )?)),
        (TransformOp::Rotate3d(ax1, a1), TransformOp::Rotate3d(ax2, a2)) => {
            let (d1, d2) = (a1.degrees(), a2.degrees());
            let axis = if d1 == 0.0 {
                ax2
            } else if d2 == 0.0 {
                ax1
            } else {
                let u1 = normalized_axis(ax1)?;
                let u2 = normalized_axis(ax2)?;
                if u1.distance(u2) > 1e-4 {
                    return None;
                }
                u1.to_array()
            };
            Some(TransformOp::Rotate3d(axis, Angle::from_degrees(lerp_f32(d1, d2, t))?))
        }
        (TransformOp::Perspective(d1), TransformOp::Perspective(d2)) if d1 > 0.0 && d2 > 0.0 => {
            let inv = lerp_f32(1.0 / d1, 1.0 / d2, t);
            (inv > 0.0).then(|| TransformOp::Perspective(1.0 / inv))
        }
        _ => None,
    }
}

fn has_nonzero_percent(ops: &[TransformOp]) -> bool {
    ops.iter().any(|op| match op {
        TransformOp::Translate(x, y) => {
            matches!(x, LengthPercentage::Percent(p) if *p != 0.0)
                || matches!(y, LengthPercentage::Percent(p) if *p != 0.0)
        }
        _ => false,
    })
}
