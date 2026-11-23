use super::*;

fn color(value: Color) -> [f32; 4] {
    [value.r, value.g, value.b, value.a]
}

fn pair(x: LengthPercentage, y: LengthPercentage) -> UiPosition2 {
    UiPosition2 {
        x: length(x),
        y: length(y),
    }
}

/// A position both of whose axes are offsets from the near edge, which is
/// the only kind the record holds.
fn position(value: BackgroundPosition) -> Option<UiPosition2> {
    match (value.x, value.y) {
        (BackgroundPositionAxis::Offset(x), BackgroundPositionAxis::Offset(y)) => Some(pair(x, y)),
        _ => None,
    }
}

pub(super) fn shadow(value: &BoxShadow) -> UiShadow {
    UiShadow {
        offset_x: UiLengthPercentage::px(value.offset_x),
        offset_y: UiLengthPercentage::px(value.offset_y),
        blur: UiLengthPercentage::px(value.blur_radius),
        spread: UiLengthPercentage::px(value.spread_radius),
        color: color(value.color),
        inset: value.inset.into(),
    }
}

pub(super) fn drop_shadow(value: DropShadow) -> UiDropShadow {
    let (color, current_color) = match value.color {
        ColorOrCurrent::CurrentColor => ([0.0; 4], true),
        ColorOrCurrent::Color(value) => (color(value), false),
    };
    UiDropShadow {
        offset_x: UiLengthPercentage::px(value.offset_x),
        offset_y: UiLengthPercentage::px(value.offset_y),
        blur: UiLengthPercentage::px(value.blur_radius),
        color,
        current_color: current_color.into(),
    }
}

pub(super) fn gradient(value: &Gradient, out: &mut impl UiValueArena) -> Option<UiGradient> {
    let geometry = match value.geometry {
        GradientGeometry::Linear {
            direction: LinearDirection::Angle(angle),
        } => UiGradientGeometryData::Linear(UiAngle {
            radians: angle.radians(),
        }),
        // A corner's angle depends on the box the gradient lands on.
        GradientGeometry::Linear {
            direction: LinearDirection::Corner { .. },
        } => return None,
        GradientGeometry::Radial { shape, center } => {
            UiGradientGeometryData::Radial(UiGradientRadial {
                shape: match shape {
                    RadialGradientShape::Circle => UiRadialGradientShape::Circle,
                    RadialGradientShape::Ellipse => UiRadialGradientShape::Ellipse,
                },
                position: position(center)?,
            })
        }
        GradientGeometry::Conic { from, center } => {
            UiGradientGeometryData::Conic(UiGradientConic {
                from: UiAngle {
                    radians: from.radians(),
                },
                position: position(center)?,
            })
        }
    };
    let stops: Vec<_> = value
        .stops
        .iter()
        .map(|stop| UiGradientStop {
            color: color(stop.color),
            position: match stop.position {
                Some(position) => UiOptionLengthPercentage::some(length(position)),
                None => UiOptionLengthPercentage::none(),
            },
        })
        .collect();
    Some(UiGradient {
        geometry: UiGradientGeometry::new(geometry),
        stops: out.push_slice(&stops),
    })
}

/// A radius given as a length; one measured to a side has no record.
fn radius(value: ShapeRadius) -> Option<UiLengthPercentage> {
    match value {
        ShapeRadius::Length(value) => Some(length(value)),
        ShapeRadius::ClosestSide | ShapeRadius::FarthestSide => None,
    }
}

pub(super) fn clip(value: &ClipPath, out: &mut impl UiValueArena) -> Option<UiClipPath> {
    Some(UiClipPath::new(match value {
        ClipPath::None => UiClipPathData::None,
        ClipPath::Inset { insets, radii } => UiClipPathData::Inset(UiClipInset {
            edges: UiEdgeSizes {
                top: length(insets.top),
                right: length(insets.right),
                bottom: length(insets.bottom),
                left: length(insets.left),
            },
            radii: UiCornerRadii {
                top_left: pair(radii.top_left[0], radii.top_left[1]),
                top_right: pair(radii.top_right[0], radii.top_right[1]),
                bottom_right: pair(radii.bottom_right[0], radii.bottom_right[1]),
                bottom_left: pair(radii.bottom_left[0], radii.bottom_left[1]),
            },
        }),
        ClipPath::Circle { radius: r, at } => UiClipPathData::Circle(UiClipCircle {
            radius: radius(*r)?,
            position: position(*at)?,
        }),
        ClipPath::Ellipse { radii, at } => UiClipPathData::Ellipse(UiClipEllipse {
            radii: UiPosition2 {
                x: radius(radii[0])?,
                y: radius(radii[1])?,
            },
            position: position(*at)?,
        }),
        ClipPath::Polygon { rule, points } => {
            let points: Vec<_> = points
                .iter()
                .map(|point| pair(point[0], point[1]))
                .collect();
            UiClipPathData::Polygon(UiClipPolygon {
                points: out.push_slice(&points),
                fill_rule: match rule {
                    FillRule::NonZero => UiFillRule::NonZero,
                    FillRule::EvenOdd => UiFillRule::EvenOdd,
                },
            })
        }
    }))
}
