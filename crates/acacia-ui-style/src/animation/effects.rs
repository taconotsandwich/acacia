//! Filter, shadow, and clip-path animatable encodings and interpolation rules.

use acacia_core::Color;
use acacia_ui_api::UIFillRule;
use acacia_value::Value;

use crate::dimension::Angle;
use crate::property::{
    BackgroundPosition, BoxShadow, ClipPath, ColorOrCurrent, Corners, DropShadow, FilterList, FilterOp,
    LengthPercentage, ShapeRadius, Sides, TextShadow,
};

use super::Animatable;
use super::values::{
    TRANSPARENT, as_f32, color_to_vec4, decode_bg_position, interpolate_bg_axis, lerp_color, lerp_f32, lerp_lp, step,
    vec4_to_color,
};

impl Animatable for FilterList {
    fn to_animatable(&self) -> Option<Value> {
        filter_list_to_animatable(self, None)
    }

    fn with_animatable(&self, value: &Value) -> Self {
        decode_filter_list(value).unwrap_or_else(|| self.clone())
    }
}

impl Animatable for Vec<BoxShadow> {
    fn to_animatable(&self) -> Option<Value> {
        box_shadows_to_animatable(self, None)
    }

    fn with_animatable(&self, value: &Value) -> Self {
        decode_box_shadows(value).unwrap_or_else(|| self.clone())
    }
}

impl Animatable for TextShadow {
    fn to_animatable(&self) -> Option<Value> {
        text_shadow_to_animatable(*self, None)
    }

    fn with_animatable(&self, value: &Value) -> Self {
        decode_text_shadow(value).unwrap_or(*self)
    }
}

fn encode_color_or_current(color: ColorOrCurrent, current_color: Option<Color>) -> Value {
    match color {
        ColorOrCurrent::Color(c) => color_to_vec4(c),
        ColorOrCurrent::CurrentColor => match current_color {
            Some(c) => color_to_vec4(c),
            None => Value::Bool(true),
        },
    }
}

fn decode_color_or_current(value: &Value) -> Option<ColorOrCurrent> {
    match value {
        Value::Bool(true) => Some(ColorOrCurrent::CurrentColor),
        other => Some(ColorOrCurrent::Color(vec4_to_color(other)?)),
    }
}

fn lerp_color_or_current(a: ColorOrCurrent, b: ColorOrCurrent, t: f32) -> Option<ColorOrCurrent> {
    match (a, b) {
        (ColorOrCurrent::Color(ca), ColorOrCurrent::Color(cb)) => Some(ColorOrCurrent::Color(lerp_color(ca, cb, t))),
        (ColorOrCurrent::CurrentColor, ColorOrCurrent::CurrentColor) => Some(ColorOrCurrent::CurrentColor),
        _ => None,
    }
}

pub(crate) fn box_shadows_to_animatable(shadows: &[BoxShadow], current_color: Option<Color>) -> Option<Value> {
    Some(Value::List(
        shadows
            .iter()
            .map(|shadow| {
                Value::List(vec![
                    Value::Bool(shadow.inset),
                    Value::from_f32(shadow.offset_x),
                    Value::from_f32(shadow.offset_y),
                    Value::from_f32(shadow.blur_radius),
                    Value::from_f32(shadow.spread_radius),
                    encode_color_or_current(shadow.color, current_color),
                ])
            })
            .collect(),
    ))
}

pub(crate) fn text_shadow_to_animatable(shadow: TextShadow, current_color: Option<Color>) -> Option<Value> {
    Some(match shadow {
        TextShadow::None => Value::List(Vec::new()),
        TextShadow::Offset { x, y, blur, color } => Value::List(vec![
            Value::from_f32(x),
            Value::from_f32(y),
            Value::from_f32(blur),
            encode_color_or_current(color, current_color),
        ]),
    })
}

impl Animatable for ClipPath {
    fn to_animatable(&self) -> Option<Value> {
        encode_clip_path(self)
    }

    fn with_animatable(&self, value: &Value) -> Self {
        decode_clip_path(value).unwrap_or_else(|| self.clone())
    }
}

/// Converts a `FilterList` to a dynamic [`Value`], resolving `currentcolor`
/// inside `drop-shadow()` when `current_color` is supplied.
pub(crate) fn filter_list_to_animatable(list: &FilterList, current_color: Option<Color>) -> Option<Value> {
    let mut encoded = Vec::with_capacity(list.ops().len());
    for &op in list.ops() {
        encoded.push(encode_filter_op(op, current_color));
    }
    Some(Value::List(encoded))
}

pub(crate) fn interpolate_filter(a: &Value, b: &Value, t: f32) -> Value {
    if t == 0.0 {
        return a.clone();
    }
    if t == 1.0 {
        return b.clone();
    }
    let (Some(fa), Some(fb)) = (decode_filter_list(a), decode_filter_list(b)) else {
        return step(a, b, t);
    };
    let (ops_a, ops_b) = (fa.ops(), fb.ops());
    let len = ops_a.len().max(ops_b.len());
    let mut blended = Vec::with_capacity(len);
    for idx in 0..len {
        let op = match (ops_a.get(idx).copied(), ops_b.get(idx).copied()) {
            (Some(oa), Some(ob)) => interpolate_filter_op(oa, ob, t),
            (Some(oa), None) => interpolate_filter_op(oa, identity_filter_op(oa), t),
            (None, Some(ob)) => interpolate_filter_op(identity_filter_op(ob), ob, t),
            (None, None) => None,
        };
        let Some(op) = op else {
            return step(a, b, t);
        };
        blended.push(op);
    }
    FilterList::new(blended)
        .to_animatable()
        .unwrap_or_else(|| step(a, b, t))
}

pub(crate) fn interpolate_shadow(a: &Value, b: &Value, t: f32) -> Value {
    if t == 0.0 {
        return a.clone();
    }
    if t == 1.0 {
        return b.clone();
    }
    if let (Some(ta), Some(tb)) = (decode_text_shadow(a), decode_text_shadow(b)) {
        let zero = TextShadow::Offset {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            color: ColorOrCurrent::Color(TRANSPARENT),
        };
        let (sa, sb) = match (ta, tb) {
            (TextShadow::None, TextShadow::None) => return Value::List(Vec::new()),
            (TextShadow::None, other) => (zero, other),
            (other, TextShadow::None) => (other, zero),
            (sa, sb) => (sa, sb),
        };
        if let (
            TextShadow::Offset {
                x: x1,
                y: y1,
                blur: b1,
                color: c1,
            },
            TextShadow::Offset {
                x: x2,
                y: y2,
                blur: b2,
                color: c2,
            },
        ) = (sa, sb)
        {
            let Some(color) = lerp_color_or_current(c1, c2, t) else {
                return step(a, b, t);
            };
            return TextShadow::Offset {
                x: lerp_f32(x1, x2, t),
                y: lerp_f32(y1, y2, t),
                blur: lerp_f32(b1, b2, t).max(0.0),
                color,
            }
            .to_animatable()
            .unwrap_or_else(|| step(a, b, t));
        }
    }
    let (Some(ba), Some(bb)) = (decode_box_shadows(a), decode_box_shadows(b)) else {
        return step(a, b, t);
    };
    let len = ba.len().max(bb.len());
    let mut out = Vec::with_capacity(len);
    for idx in 0..len {
        let (sa, sb) = match (ba.get(idx).copied(), bb.get(idx).copied()) {
            (Some(sa), Some(sb)) => (sa, sb),
            (Some(sa), None) => (sa, zero_box_shadow(sa.inset)),
            (None, Some(sb)) => (zero_box_shadow(sb.inset), sb),
            (None, None) => return step(a, b, t),
        };
        if sa.inset != sb.inset {
            return step(a, b, t);
        }
        let Some(color) = lerp_color_or_current(sa.color, sb.color, t) else {
            return step(a, b, t);
        };
        out.push(BoxShadow {
            offset_x: lerp_f32(sa.offset_x, sb.offset_x, t),
            offset_y: lerp_f32(sa.offset_y, sb.offset_y, t),
            blur_radius: lerp_f32(sa.blur_radius, sb.blur_radius, t).max(0.0),
            spread_radius: lerp_f32(sa.spread_radius, sb.spread_radius, t),
            color,
            inset: sa.inset,
        });
    }
    out.to_animatable().unwrap_or_else(|| step(a, b, t))
}

pub(crate) fn interpolate_clip_path(a: &Value, b: &Value, t: f32) -> Value {
    if t == 0.0 {
        return a.clone();
    }
    if t == 1.0 {
        return b.clone();
    }
    let (Some(ca), Some(cb)) = (decode_clip_path(a), decode_clip_path(b)) else {
        return step(a, b, t);
    };
    let blended = match (ca, cb) {
        (ClipPath::Inset { insets: ia, radii: ra }, ClipPath::Inset { insets: ib, radii: rb }) => (|| {
            let insets = Sides {
                top: lerp_lp(ia.top, ib.top, t)?,
                right: lerp_lp(ia.right, ib.right, t)?,
                bottom: lerp_lp(ia.bottom, ib.bottom, t)?,
                left: lerp_lp(ia.left, ib.left, t)?,
            };
            let radii = Corners {
                top_left: [
                    lerp_nonneg_lp(ra.top_left[0], rb.top_left[0], t)?,
                    lerp_nonneg_lp(ra.top_left[1], rb.top_left[1], t)?,
                ],
                top_right: [
                    lerp_nonneg_lp(ra.top_right[0], rb.top_right[0], t)?,
                    lerp_nonneg_lp(ra.top_right[1], rb.top_right[1], t)?,
                ],
                bottom_right: [
                    lerp_nonneg_lp(ra.bottom_right[0], rb.bottom_right[0], t)?,
                    lerp_nonneg_lp(ra.bottom_right[1], rb.bottom_right[1], t)?,
                ],
                bottom_left: [
                    lerp_nonneg_lp(ra.bottom_left[0], rb.bottom_left[0], t)?,
                    lerp_nonneg_lp(ra.bottom_left[1], rb.bottom_left[1], t)?,
                ],
            };
            Some(ClipPath::Inset { insets, radii })
        })(),
        (ClipPath::Circle { radius: ra, at: aa }, ClipPath::Circle { radius: rb, at: ab }) => (|| {
            let radius = lerp_shape_radius(ra, rb, t)?;
            let at = BackgroundPosition {
                x: interpolate_bg_axis(aa.x, ab.x, t)?,
                y: interpolate_bg_axis(aa.y, ab.y, t)?,
            };
            Some(ClipPath::Circle { radius, at })
        })(),
        (ClipPath::Ellipse { radii: ra, at: aa }, ClipPath::Ellipse { radii: rb, at: ab }) => (|| {
            let radii = [lerp_shape_radius(ra[0], rb[0], t)?, lerp_shape_radius(ra[1], rb[1], t)?];
            let at = BackgroundPosition {
                x: interpolate_bg_axis(aa.x, ab.x, t)?,
                y: interpolate_bg_axis(aa.y, ab.y, t)?,
            };
            Some(ClipPath::Ellipse { radii, at })
        })(),
        (ClipPath::Polygon { rule: ra, points: pa }, ClipPath::Polygon { rule: rb, points: pb })
            if ra == rb && pa.len() == pb.len() =>
        {
            let points = pa
                .into_iter()
                .zip(pb)
                .map(|([ax, ay], [bx, by])| Some([lerp_lp(ax, bx, t)?, lerp_lp(ay, by, t)?]))
                .collect::<Option<Vec<_>>>();
            points.map(|points| ClipPath::Polygon { rule: ra, points })
        }
        _ => None,
    };
    blended.and_then(|c| c.to_animatable()).unwrap_or_else(|| step(a, b, t))
}

fn encode_filter_op(op: FilterOp, current_color: Option<Color>) -> Value {
    match op {
        FilterOp::Blur(r) => Value::List(vec![Value::String("blur".to_owned()), Value::from_f32(r)]),
        FilterOp::Brightness(v) => Value::List(vec![Value::String("brightness".to_owned()), Value::from_f32(v)]),
        FilterOp::Contrast(v) => Value::List(vec![Value::String("contrast".to_owned()), Value::from_f32(v)]),
        FilterOp::Grayscale(v) => Value::List(vec![Value::String("grayscale".to_owned()), Value::from_f32(v)]),
        FilterOp::Opacity(v) => Value::List(vec![Value::String("opacity".to_owned()), Value::from_f32(v)]),
        FilterOp::Saturate(v) => Value::List(vec![Value::String("saturate".to_owned()), Value::from_f32(v)]),
        FilterOp::Sepia(v) => Value::List(vec![Value::String("sepia".to_owned()), Value::from_f32(v)]),
        FilterOp::Invert(v) => Value::List(vec![Value::String("invert".to_owned()), Value::from_f32(v)]),
        FilterOp::HueRotate(angle) => Value::List(vec![
            Value::String("hue_rotate".to_owned()),
            Value::from_f32(angle.degrees()),
        ]),
        FilterOp::DropShadow(shadow) => {
            let color_val = match shadow.color {
                ColorOrCurrent::Color(c) => color_to_vec4(c),
                ColorOrCurrent::CurrentColor => match current_color {
                    Some(c) => color_to_vec4(c),
                    None => Value::Bool(true),
                },
            };
            Value::List(vec![
                Value::String("drop_shadow".to_owned()),
                Value::from_f32(shadow.offset_x),
                Value::from_f32(shadow.offset_y),
                Value::from_f32(shadow.blur_radius),
                color_val,
            ])
        }
    }
}

fn decode_filter_op(value: &Value) -> Option<FilterOp> {
    let Value::List(items) = value else {
        return None;
    };
    let Value::String(tag) = items.first()? else {
        return None;
    };
    match (tag.as_str(), items.as_slice()) {
        ("blur", [_, v]) => Some(FilterOp::Blur(as_f32(v)?)),
        ("brightness", [_, v]) => Some(FilterOp::Brightness(as_f32(v)?)),
        ("contrast", [_, v]) => Some(FilterOp::Contrast(as_f32(v)?)),
        ("grayscale", [_, v]) => Some(FilterOp::Grayscale(as_f32(v)?)),
        ("opacity", [_, v]) => Some(FilterOp::Opacity(as_f32(v)?)),
        ("saturate", [_, v]) => Some(FilterOp::Saturate(as_f32(v)?)),
        ("sepia", [_, v]) => Some(FilterOp::Sepia(as_f32(v)?)),
        ("invert", [_, v]) => Some(FilterOp::Invert(as_f32(v)?)),
        ("hue_rotate", [_, v]) => Some(FilterOp::HueRotate(Angle::from_degrees(as_f32(v)?)?)),
        ("drop_shadow", [_, ox, oy, blur, color_val]) => {
            let color = match color_val {
                Value::Bool(true) => ColorOrCurrent::CurrentColor,
                other => ColorOrCurrent::Color(vec4_to_color(other)?),
            };
            Some(FilterOp::DropShadow(DropShadow {
                offset_x: as_f32(ox)?,
                offset_y: as_f32(oy)?,
                blur_radius: as_f32(blur)?,
                color,
            }))
        }
        _ => None,
    }
}

fn decode_filter_list(value: &Value) -> Option<FilterList> {
    let Value::List(items) = value else {
        return None;
    };
    let mut ops = Vec::with_capacity(items.len());
    for item in items {
        ops.push(decode_filter_op(item)?);
    }
    Some(FilterList::new(ops))
}

fn identity_filter_op(op: FilterOp) -> FilterOp {
    match op {
        FilterOp::Blur(_) => FilterOp::Blur(0.0),
        FilterOp::Brightness(_) => FilterOp::Brightness(1.0),
        FilterOp::Contrast(_) => FilterOp::Contrast(1.0),
        FilterOp::Grayscale(_) => FilterOp::Grayscale(0.0),
        FilterOp::Opacity(_) => FilterOp::Opacity(1.0),
        FilterOp::Saturate(_) => FilterOp::Saturate(1.0),
        FilterOp::Sepia(_) => FilterOp::Sepia(0.0),
        FilterOp::Invert(_) => FilterOp::Invert(0.0),
        FilterOp::HueRotate(_) => FilterOp::HueRotate(Angle::ZERO),
        FilterOp::DropShadow(_) => FilterOp::DropShadow(DropShadow {
            offset_x: 0.0,
            offset_y: 0.0,
            blur_radius: 0.0,
            color: ColorOrCurrent::Color(TRANSPARENT),
        }),
    }
}

fn interpolate_filter_op(a: FilterOp, b: FilterOp, t: f32) -> Option<FilterOp> {
    match (a, b) {
        (FilterOp::Blur(x), FilterOp::Blur(y)) => Some(FilterOp::Blur(lerp_f32(x, y, t).max(0.0))),
        (FilterOp::Brightness(x), FilterOp::Brightness(y)) => Some(FilterOp::Brightness(lerp_f32(x, y, t).max(0.0))),
        (FilterOp::Contrast(x), FilterOp::Contrast(y)) => Some(FilterOp::Contrast(lerp_f32(x, y, t).max(0.0))),
        (FilterOp::Saturate(x), FilterOp::Saturate(y)) => Some(FilterOp::Saturate(lerp_f32(x, y, t).max(0.0))),
        (FilterOp::Grayscale(x), FilterOp::Grayscale(y)) => {
            Some(FilterOp::Grayscale(lerp_f32(x, y, t).clamp(0.0, 1.0)))
        }
        (FilterOp::Opacity(x), FilterOp::Opacity(y)) => Some(FilterOp::Opacity(lerp_f32(x, y, t).clamp(0.0, 1.0))),
        (FilterOp::Sepia(x), FilterOp::Sepia(y)) => Some(FilterOp::Sepia(lerp_f32(x, y, t).clamp(0.0, 1.0))),
        (FilterOp::Invert(x), FilterOp::Invert(y)) => Some(FilterOp::Invert(lerp_f32(x, y, t).clamp(0.0, 1.0))),
        (FilterOp::HueRotate(x), FilterOp::HueRotate(y)) => Some(FilterOp::HueRotate(Angle::from_degrees(lerp_f32(
            x.degrees(),
            y.degrees(),
            t,
        ))?)),
        (FilterOp::DropShadow(sa), FilterOp::DropShadow(sb)) => {
            let color = match (sa.color, sb.color) {
                (ColorOrCurrent::Color(ca), ColorOrCurrent::Color(cb)) => ColorOrCurrent::Color(lerp_color(ca, cb, t)),
                (ColorOrCurrent::CurrentColor, ColorOrCurrent::CurrentColor) => ColorOrCurrent::CurrentColor,
                _ => return None,
            };
            Some(FilterOp::DropShadow(DropShadow {
                offset_x: lerp_f32(sa.offset_x, sb.offset_x, t),
                offset_y: lerp_f32(sa.offset_y, sb.offset_y, t),
                blur_radius: lerp_f32(sa.blur_radius, sb.blur_radius, t).max(0.0),
                color,
            }))
        }
        _ => None,
    }
}

fn decode_box_shadows(value: &Value) -> Option<Vec<BoxShadow>> {
    let Value::List(items) = value else {
        return None;
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Value::List(fields) = item else {
            return None;
        };
        let [Value::Bool(inset), ox, oy, blur, spread, color] = fields.as_slice() else {
            return None;
        };
        out.push(BoxShadow {
            offset_x: as_f32(ox)?,
            offset_y: as_f32(oy)?,
            blur_radius: as_f32(blur)?,
            spread_radius: as_f32(spread)?,
            color: decode_color_or_current(color)?,
            inset: *inset,
        });
    }
    Some(out)
}

fn decode_text_shadow(value: &Value) -> Option<TextShadow> {
    let Value::List(items) = value else {
        return None;
    };
    if items.is_empty() {
        return Some(TextShadow::None);
    }
    let [ox, oy, blur, color] = items.as_slice() else {
        return None;
    };
    Some(TextShadow::Offset {
        x: as_f32(ox)?,
        y: as_f32(oy)?,
        blur: as_f32(blur)?,
        color: decode_color_or_current(color)?,
    })
}

fn zero_box_shadow(inset: bool) -> BoxShadow {
    BoxShadow {
        offset_x: 0.0,
        offset_y: 0.0,
        blur_radius: 0.0,
        spread_radius: 0.0,
        color: ColorOrCurrent::Color(TRANSPARENT),
        inset,
    }
}

fn encode_shape_radius(r: ShapeRadius) -> Option<Value> {
    Some(match r {
        ShapeRadius::ClosestSide => Value::String("closest_side".to_owned()),
        ShapeRadius::FarthestSide => Value::String("farthest_side".to_owned()),
        ShapeRadius::Length(lp) => lp.to_animatable()?,
    })
}

fn decode_shape_radius(v: &Value) -> Option<ShapeRadius> {
    match v {
        Value::String(s) if s == "closest_side" => Some(ShapeRadius::ClosestSide),
        Value::String(s) if s == "farthest_side" => Some(ShapeRadius::FarthestSide),
        Value::Float(_) | Value::Length(_) => Some(ShapeRadius::Length(LengthPercentage::Px(0.0).with_animatable(v))),
        _ => None,
    }
}

fn lerp_shape_radius(a: ShapeRadius, b: ShapeRadius, t: f32) -> Option<ShapeRadius> {
    match (a, b) {
        (ShapeRadius::ClosestSide, ShapeRadius::ClosestSide) => Some(ShapeRadius::ClosestSide),
        (ShapeRadius::FarthestSide, ShapeRadius::FarthestSide) => Some(ShapeRadius::FarthestSide),
        (ShapeRadius::Length(la), ShapeRadius::Length(lb)) => lerp_lp(la, lb, t).map(ShapeRadius::Length),
        _ => None,
    }
}

fn encode_clip_path(clip: &ClipPath) -> Option<Value> {
    match clip {
        ClipPath::None => None,
        ClipPath::Inset { insets, radii } => {
            let mut items = Vec::with_capacity(13);
            items.push(Value::String("inset".to_owned()));
            for lp in [insets.top, insets.right, insets.bottom, insets.left] {
                items.push(lp.to_animatable()?);
            }
            for [rx, ry] in [radii.top_left, radii.top_right, radii.bottom_right, radii.bottom_left] {
                items.push(rx.to_animatable()?);
                items.push(ry.to_animatable()?);
            }
            Some(Value::List(items))
        }
        ClipPath::Circle { radius, at } => Some(Value::List(vec![
            Value::String("circle".to_owned()),
            encode_shape_radius(*radius)?,
            at.to_animatable()?,
        ])),
        ClipPath::Ellipse { radii, at } => Some(Value::List(vec![
            Value::String("ellipse".to_owned()),
            encode_shape_radius(radii[0])?,
            encode_shape_radius(radii[1])?,
            at.to_animatable()?,
        ])),
        ClipPath::Polygon { rule, points } => {
            let mut items = Vec::with_capacity(2 + points.len() * 2);
            items.push(Value::String("polygon".to_owned()));
            items.push(Value::Bool(*rule == UIFillRule::EvenOdd));
            for [px, py] in points {
                items.push(px.to_animatable()?);
                items.push(py.to_animatable()?);
            }
            Some(Value::List(items))
        }
    }
}

fn decode_clip_path(value: &Value) -> Option<ClipPath> {
    let Value::List(items) = value else {
        return None;
    };
    let Value::String(tag) = items.first()? else {
        return None;
    };
    let lp_at = |idx: usize| -> Option<LengthPercentage> {
        let v = items.get(idx)?;
        matches!(v, Value::Float(_) | Value::Length(_)).then(|| LengthPercentage::Px(0.0).with_animatable(v))
    };
    match tag.as_str() {
        "inset" if items.len() == 13 => Some(ClipPath::Inset {
            insets: Sides {
                top: lp_at(1)?,
                right: lp_at(2)?,
                bottom: lp_at(3)?,
                left: lp_at(4)?,
            },
            radii: Corners {
                top_left: [lp_at(5)?, lp_at(6)?],
                top_right: [lp_at(7)?, lp_at(8)?],
                bottom_right: [lp_at(9)?, lp_at(10)?],
                bottom_left: [lp_at(11)?, lp_at(12)?],
            },
        }),
        "circle" if items.len() == 3 => Some(ClipPath::Circle {
            radius: decode_shape_radius(&items[1])?,
            at: decode_bg_position(&items[2])?,
        }),
        "ellipse" if items.len() == 4 => Some(ClipPath::Ellipse {
            radii: [decode_shape_radius(&items[1])?, decode_shape_radius(&items[2])?],
            at: decode_bg_position(&items[3])?,
        }),
        "polygon" if items.len() >= 2 && (items.len() - 2) % 2 == 0 => {
            let Value::Bool(even_odd) = items[1] else {
                return None;
            };
            let rule = if even_odd {
                UIFillRule::EvenOdd
            } else {
                UIFillRule::NonZero
            };
            let mut points = Vec::with_capacity((items.len() - 2) / 2);
            let mut idx = 2;
            while idx < items.len() {
                points.push([lp_at(idx)?, lp_at(idx + 1)?]);
                idx += 2;
            }
            Some(ClipPath::Polygon { rule, points })
        }
        _ => None,
    }
}

fn lerp_nonneg_lp(a: LengthPercentage, b: LengthPercentage, t: f32) -> Option<LengthPercentage> {
    Some(match lerp_lp(a, b, t)? {
        LengthPercentage::Px(v) => LengthPercentage::Px(v.max(0.0)),
        LengthPercentage::Percent(v) => LengthPercentage::Percent(v.max(0.0)),
        other => other,
    })
}
