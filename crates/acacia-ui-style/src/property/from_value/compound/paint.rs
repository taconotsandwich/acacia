use super::*;
use acacia_core::Color;
fn color([r, g, b, a]: [f32; 4]) -> Option<Color> {
    Some(Color {
        r: finite(r)?,
        g: finite(g)?,
        b: finite(b)?,
        a: finite(a)?,
    })
}

fn position(value: UiPosition2) -> Option<BackgroundPosition> {
    Some(BackgroundPosition {
        x: BackgroundPositionAxis::Offset(axis(value.x)?),
        y: BackgroundPositionAxis::Offset(axis(value.y)?),
    })
}

pub(super) fn shadow(value: UiShadow) -> Option<BoxShadow> {
    Some(BoxShadow {
        offset_x: pixels(value.offset_x)?,
        offset_y: pixels(value.offset_y)?,
        blur_radius: nonnegative(pixels(value.blur)?)?,
        spread_radius: pixels(value.spread)?,
        color: color(value.color)?,
        inset: value.inset.into(),
    })
}

pub(super) fn drop_shadow(value: UiDropShadow) -> Option<DropShadow> {
    Some(DropShadow {
        offset_x: pixels(value.offset_x)?,
        offset_y: pixels(value.offset_y)?,
        blur_radius: nonnegative(pixels(value.blur)?)?,
        color: if value.current_color.into() {
            ColorOrCurrent::CurrentColor
        } else {
            ColorOrCurrent::Color(color(value.color)?)
        },
    })
}

pub(super) fn gradient(value: UiGradient, arena: &[u8]) -> Option<Gradient> {
    let stops = list(arena, value.stops)?;
    if stops.len() < 2 {
        return None;
    }
    let geometry = match value.geometry.data().ok()? {
        UiGradientGeometryData::Linear(angle) => GradientGeometry::Linear {
            direction: LinearDirection::Angle(Angle::from_radians(angle.radians)?),
        },
        UiGradientGeometryData::Radial(radial) => GradientGeometry::Radial {
            shape: radial.shape,
            center: position(radial.position)?,
        },
        UiGradientGeometryData::Conic(conic) => GradientGeometry::Conic {
            from: Angle::from_radians(conic.from.radians)?,
            center: position(conic.position)?,
        },
    };
    let conic = matches!(geometry, GradientGeometry::Conic { .. });
    let stops = stops
        .into_iter()
        .map(|stop| {
            Some(GradientStop {
                color: color(stop.color)?,
                position: match stop.position.get() {
                    // A conic line runs around a point, where a length means
                    // nothing; its stops are shares of a turn.
                    Some(value) => match axis(value)? {
                        LengthPercentage::Px(_) if conic => return None,
                        position => Some(position),
                    },
                    None => None,
                },
            })
        })
        .collect::<Option<_>>()?;
    Some(Gradient {
        geometry,
        stops,
        repeating: false,
        color_space: GradientColorSpace::Srgb,
        hue_interpolation: HueInterpolation::Shorter,
    })
}

fn radius(value: UiLengthPercentage) -> Option<LengthPercentage> {
    nonnegative(value.value)?;
    axis(value)
}

fn corner(value: UiPosition2) -> Option<[LengthPercentage; 2]> {
    Some([radius(value.x)?, radius(value.y)?])
}

pub(super) fn clip(value: UiClipPath, arena: &[u8]) -> Option<ClipPath> {
    Some(match value.data().ok()? {
        UiClipPathData::None => ClipPath::None,
        UiClipPathData::Inset(inset) => ClipPath::Inset {
            insets: Sides {
                top: axis(inset.edges.top)?,
                right: axis(inset.edges.right)?,
                bottom: axis(inset.edges.bottom)?,
                left: axis(inset.edges.left)?,
            },
            radii: Corners {
                top_left: corner(inset.radii.top_left)?,
                top_right: corner(inset.radii.top_right)?,
                bottom_right: corner(inset.radii.bottom_right)?,
                bottom_left: corner(inset.radii.bottom_left)?,
            },
        },
        UiClipPathData::Circle(circle) => ClipPath::Circle {
            radius: ShapeRadius::Length(radius(circle.radius)?),
            at: position(circle.position)?,
        },
        UiClipPathData::Ellipse(ellipse) => ClipPath::Ellipse {
            radii: [
                ShapeRadius::Length(radius(ellipse.radii.x)?),
                ShapeRadius::Length(radius(ellipse.radii.y)?),
            ],
            at: position(ellipse.position)?,
        },
        UiClipPathData::Polygon(polygon) => {
            let points = list(arena, polygon.points)?;
            if points.len() < 3 {
                return None;
            }
            ClipPath::Polygon {
                rule: polygon.fill_rule,
                points: points
                    .into_iter()
                    .map(|point| Some([axis(point.x)?, axis(point.y)?]))
                    .collect::<Option<_>>()?,
            }
        }
    })
}

impl FromStyleValue for BackgroundImage {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        match value {
            TypedValue::Gradient(gradient) => Some(Self::Gradient(gradient.clone())),
            _ => Some(Self::Url(value.text()?.to_owned())),
        }
    }
}

impl FromStyleValue for Vec<BackgroundImage> {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        BackgroundImage::from_typed_value(value).map(|v| vec![v])
    }
}

impl FromStyleValue for BackgroundPosition {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        let TypedValue::Position(position) = value else {
            return None;
        };
        Some(Self {
            x: BackgroundPositionAxis::Offset(axis(position.x)?),
            y: BackgroundPositionAxis::Offset(axis(position.y)?),
        })
    }
}

impl FromStyleValue for Vec<BackgroundPosition> {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        BackgroundPosition::from_typed_value(value).map(|v| vec![v])
    }

    fn write_typed_value(&mut self, value: &TypedValue<'_>) -> WrittenInPlace {
        match BackgroundPosition::from_typed_value(value) {
            Some(layer) => WrittenInPlace::Written(write_one_layer(self, layer)),
            None => WrittenInPlace::Refused,
        }
    }
}

impl FromStyleValue for Vec<BackgroundBox> {
    fn from_typed_value(value: &TypedValue<'_>) -> Option<Self> {
        background_box(value).map(|v| vec![v])
    }

    fn write_typed_value(&mut self, value: &TypedValue<'_>) -> WrittenInPlace {
        match background_box(value) {
            Some(layer) => WrittenInPlace::Written(write_one_layer(self, layer)),
            None => WrittenInPlace::Refused,
        }
    }
}

fn background_box(value: &TypedValue<'_>) -> Option<BackgroundBox> {
    if value.is_keyword("border-box") {
        Some(BackgroundBox::BorderBox)
    } else if value.is_keyword("padding-box") {
        Some(BackgroundBox::PaddingBox)
    } else if value.is_keyword("content-box") {
        Some(BackgroundBox::ContentBox)
    } else {
        None
    }
}
