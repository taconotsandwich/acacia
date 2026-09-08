use super::shorthand::{expand_four, parse_shorthand_lp, sides_from_four};
use super::*;

/// `none | inset() | circle() | ellipse() | polygon()`.
///
/// Every shape is written against the box it clips rather than against the
/// canvas, so nothing here needs to know where the box will land.
pub(crate) fn parse_clip_path<'i, 't>(input: &mut Parser<'i, 't>) -> Result<ClipPath, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(ClipPath::None);
    }
    let name = input
        .expect_function()
        .map_err(|_| ())?
        .as_ref()
        .to_ascii_lowercase();
    input
        .parse_nested_block(|inner| -> Result<_, ParseError<'_, ()>> {
            Ok(read_shape(&name, inner))
        })
        .unwrap_or(Err(()))
}

fn read_shape(name: &str, input: &mut Parser<'_, '_>) -> Result<ClipPath, ()> {
    let shape = match name {
        "inset" => read_inset(input)?,
        "circle" => read_circle(input)?,
        "ellipse" => read_ellipse(input)?,
        "polygon" => read_polygon(input)?,
        _ => return Err(()),
    };
    if input.is_exhausted() {
        Ok(shape)
    } else {
        Err(())
    }
}

/// `inset( <length-percentage>{1,4} [ round <radius>{1,4} [ / <radius>{1,4} ]? ]? )`.
///
/// The insets read like `margin`: one value for every edge, then two, three or
/// four in the usual order. The radii after `round` read like `border-radius`.
fn read_inset(input: &mut Parser<'_, '_>) -> Result<ClipPath, ()> {
    let insets = sides_from_four(expand_four(parse_shorthand_lp(input)?)?);
    let radii = if input
        .try_parse(|i| i.expect_ident_matching("round"))
        .is_ok()
    {
        let x = read_corner_radii(input)?;
        let y = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
            read_corner_radii(input)?
        } else {
            x
        };
        Corners {
            top_left: [x[0], y[0]],
            top_right: [x[1], y[1]],
            bottom_right: [x[2], y[2]],
            bottom_left: [x[3], y[3]],
        }
    } else {
        Corners::all([LengthPercentage::Px(0.0); 2])
    };
    Ok(ClipPath::Inset { insets, radii })
}

fn read_corner_radii(input: &mut Parser<'_, '_>) -> Result<[LengthPercentage; 4], ()> {
    let values = parse_shorthand_lp(input)?;
    if values.iter().any(|value| match value {
        LengthPercentage::Px(value) | LengthPercentage::Percent(value) => *value < 0.0,
    }) {
        return Err(());
    }
    let (tl, tr, br, bl) = expand_four(values)?;
    Ok([tl, tr, br, bl])
}

/// `circle( <shape-radius>? [ at <position> ]? )`.
fn read_circle(input: &mut Parser<'_, '_>) -> Result<ClipPath, ()> {
    let radius = input.try_parse(parse_shape_radius).unwrap_or_default();
    Ok(ClipPath::Circle {
        radius,
        at: read_shape_position(input)?,
    })
}

/// `ellipse( [ <shape-radius>{2} ]? [ at <position> ]? )`.
///
/// The two radii come as a pair or not at all: an ellipse given one radius is
/// a circle written the wrong way, and CSS refuses it rather than guessing.
fn read_ellipse(input: &mut Parser<'_, '_>) -> Result<ClipPath, ()> {
    let radii = input
        .try_parse(|inner| -> Result<[ShapeRadius; 2], ()> {
            let x = parse_shape_radius(inner)?;
            let y = parse_shape_radius(inner)?;
            Ok([x, y])
        })
        .unwrap_or_default();
    Ok(ClipPath::Ellipse {
        radii,
        at: read_shape_position(input)?,
    })
}

/// `polygon( [ <fill-rule> , ]? [ <length-percentage> <length-percentage> ]# )`.
///
/// Three points are the fewest that enclose anything; fewer is refused rather
/// than clipped to nothing, so a typo shows up as a parse error instead of a
/// blank box.
fn read_polygon(input: &mut Parser<'_, '_>) -> Result<ClipPath, ()> {
    let rule = match input.try_parse(parse_fill_rule) {
        Ok(rule) => {
            input.expect_comma().map_err(|_| ())?;
            rule
        }
        Err(()) => FillRule::default(),
    };
    let mut points = Vec::new();
    loop {
        let x = parse_length_percentage(input)?;
        let y = parse_length_percentage(input)?;
        points.push([x, y]);
        if input.try_parse(|i| i.expect_comma()).is_err() {
            break;
        }
    }
    if points.len() < 3 {
        return Err(());
    }
    Ok(ClipPath::Polygon { rule, points })
}

/// The `at <position>` a shape may end with. Left out, the shape sits in the
/// middle of the box.
fn read_shape_position(input: &mut Parser<'_, '_>) -> Result<BackgroundPosition, ()> {
    if input.try_parse(|i| i.expect_ident_matching("at")).is_err() {
        return Ok(centre());
    }
    parse_background_position(input)
}

fn centre() -> BackgroundPosition {
    BackgroundPosition {
        x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
        y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
    }
}

fn parse_shape_radius<'i, 't>(input: &mut Parser<'i, 't>) -> Result<ShapeRadius, ()> {
    if let Ok(ident) = input.try_parse(|i| i.expect_ident().map(|value| value.as_ref().to_owned()))
    {
        return match ident.to_ascii_lowercase().as_str() {
            "closest-side" => Ok(ShapeRadius::ClosestSide),
            "farthest-side" => Ok(ShapeRadius::FarthestSide),
            _ => Err(()),
        };
    }
    match parse_length_percentage(input)? {
        // A negative radius encloses nothing and is not a shape, so it is
        // refused rather than clamped to a point.
        LengthPercentage::Px(value) if value < 0.0 => Err(()),
        LengthPercentage::Percent(value) if value < 0.0 => Err(()),
        value => Ok(ShapeRadius::Length(value)),
    }
}

fn parse_fill_rule<'i, 't>(input: &mut Parser<'i, 't>) -> Result<FillRule, ()> {
    let ident = input
        .expect_ident()
        .map_err(|_| ())?
        .as_ref()
        .to_ascii_lowercase();
    match ident.as_str() {
        "nonzero" => Ok(FillRule::NonZero),
        "evenodd" => Ok(FillRule::EvenOdd),
        _ => Err(()),
    }
}
