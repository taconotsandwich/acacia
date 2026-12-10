//! `background-image`, and the gradient functions it accepts.
//!
//! Three gradient functions are written here, `linear-gradient`,
//! `radial-gradient` and `conic-gradient`, each as CSS defines it minus the
//! vocabulary the engine has no storage for: a radial gradient always ends at
//! the farthest corner, so the extent keywords and explicit radii are refused
//! rather than rounded to something else, and no gradient takes a colour space
//! to interpolate in. Everything an author does write is kept exactly
//! as written -- an angle stays an angle, a corner stays a corner, a stop's
//! position stays a length -- because none of it can be resolved without the
//! box the gradient will paint into. A conic stop is the exception: its line
//! is one turn whatever the box, so an angle stop is stored as the share of a
//! turn it is.
//!
//! There is no limit on how many stops a gradient may carry. A stop is one
//! entry in a list here and one interpolation in the rasterizer, and the ramp
//! it rasterizes into is the same fixed row whatever the list's length, so a
//! cap would buy nothing and refuse valid CSS.

use super::*;
use crate::dimension::Angle;

/// Which gradient function is being read, so the shared body reads the right
/// prelude without the functions duplicating the stop list.
#[derive(Clone, Copy)]
enum GradientFunction {
    Linear,
    Radial,
    Conic,
}

/// One of the four sides `to` may name.
#[derive(Clone, Copy, PartialEq)]
enum GradientSide {
    Top,
    Right,
    Bottom,
    Left,
}

/// The direction `linear-gradient` runs in when the author wrote none.
fn to_bottom() -> LinearDirection {
    LinearDirection::Angle(side_angle(GradientSide::Bottom))
}

pub(crate) fn parse_background_image_list<'i>(input: &mut Parser<'i>) -> Result<Vec<BackgroundImage>, ()> {
    super::advanced::parse_comma_list(input, parse_background_image)
}

/// `none | <url> | <gradient>`.
///
/// The order matters only in that `none` is an identifier and would otherwise
/// be offered to the url grammar, which reads a bare identifier as nothing at
/// all rather than as a key.
pub(crate) fn parse_background_image<'i>(input: &mut Parser<'i>) -> Result<BackgroundImage, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(BackgroundImage::None);
    }
    if let Ok(gradient) = input.try_parse(parse_gradient) {
        return Ok(BackgroundImage::Gradient(gradient));
    }
    parse_image_url(input).map(BackgroundImage::Url)
}

/// `<gradient>`: one gradient function and its whole argument list.
fn parse_gradient<'i>(input: &mut Parser<'i>) -> Result<Gradient, ()> {
    let name = input.expect_function().map_err(|_| ())?.as_ref().to_ascii_lowercase();
    let (function, repeating) = match name.as_str() {
        "linear-gradient" => (GradientFunction::Linear, false),
        "repeating-linear-gradient" => (GradientFunction::Linear, true),
        "radial-gradient" => (GradientFunction::Radial, false),
        "repeating-radial-gradient" => (GradientFunction::Radial, true),
        "conic-gradient" => (GradientFunction::Conic, false),
        "repeating-conic-gradient" => (GradientFunction::Conic, true),
        _ => return Err(()),
    };
    // A body that fails leaves its block unconsumed, which the nested parser
    // reports as an error of its own; both ways out are the same refusal.
    input
        .parse_nested_block(|inner| {
            Ok::<Option<Gradient>, ParseError<()>>(parse_gradient_body(inner, function, repeating).ok())
        })
        .map_err(|_: ParseError<()>| ())?
        .ok_or(())
}

fn parse_gradient_body<'i>(
    input: &mut Parser<'i>,
    function: GradientFunction,
    repeating: bool,
) -> Result<Gradient, ()> {
    let (geometry, (color_space, hue_interpolation)) = match function {
        GradientFunction::Linear => parse_linear_geometry(input)?,
        GradientFunction::Radial => parse_radial_geometry(input)?,
        GradientFunction::Conic => parse_conic_geometry(input)?,
    };
    let stops = parse_color_stops(input, function)?;
    Ok(Gradient {
        geometry,
        stops,
        repeating,
        color_space,
        hue_interpolation,
    })
}

/// `[ [ <angle> | to <side-or-corner> ] || <color-interpolation-method> ] ,`, or nothing.
///
/// The comma belongs to the prelude rather than to the stop list: without one
/// there is no prelude, and an author who wrote a direction without it wrote a
/// colour the colour grammar then refuses.
fn parse_linear_geometry<'i>(
    input: &mut Parser<'i>,
) -> Result<(GradientGeometry, (GradientColorSpace, HueInterpolation)), ()> {
    let prelude = input.try_parse(|input| {
        let mut direction = input.try_parse(parse_linear_direction).ok();
        let interp = input.try_parse(super::color::parse_color_interpolation_method).ok();
        if direction.is_none() && interp.is_some() {
            direction = input.try_parse(parse_linear_direction).ok();
        }
        if direction.is_none() && interp.is_none() {
            return Err(());
        }
        input.expect_comma().map_err(|_| ())?;
        Ok::<_, ()>((direction, interp))
    });
    let (direction, interp) = prelude.unwrap_or((None, None));
    Ok((
        GradientGeometry::Linear {
            direction: direction.unwrap_or_else(to_bottom),
        },
        interp.unwrap_or_default(),
    ))
}

fn parse_linear_direction<'i>(input: &mut Parser<'i>) -> Result<LinearDirection, ()> {
    if let Ok(angle) = input.try_parse(crate::dimension::angle) {
        return Ok(LinearDirection::Angle(angle));
    }
    input.expect_ident_matching("to").map_err(|_| ())?;
    let first = parse_gradient_side(input)?;
    let Ok(second) = input.try_parse(parse_gradient_side) else {
        return Ok(LinearDirection::Angle(side_angle(first)));
    };
    let (horizontal, vertical) = match (is_horizontal(first), is_horizontal(second)) {
        (true, false) => (first, second),
        (false, true) => (second, first),
        // `to left right` and `to top bottom` name no corner.
        _ => return Err(()),
    };
    Ok(LinearDirection::Corner {
        right: horizontal == GradientSide::Right,
        bottom: vertical == GradientSide::Bottom,
    })
}

fn parse_gradient_side<'i>(input: &mut Parser<'i>) -> Result<GradientSide, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "top" => Ok(GradientSide::Top),
        "right" => Ok(GradientSide::Right),
        "bottom" => Ok(GradientSide::Bottom),
        "left" => Ok(GradientSide::Left),
        _ => Err(()),
    }
}

fn is_horizontal(side: GradientSide) -> bool {
    matches!(side, GradientSide::Left | GradientSide::Right)
}

/// The angle a named side stands for: zero points up and turns clockwise, so
/// `to top` is no rotation and each further side is a quarter turn on.
fn side_angle(side: GradientSide) -> Angle {
    let degrees = match side {
        GradientSide::Top => 0.0,
        GradientSide::Right => 90.0,
        GradientSide::Bottom => 180.0,
        GradientSide::Left => 270.0,
    };
    Angle::from_degrees(degrees).unwrap_or(Angle::ZERO)
}

/// `[ [ circle | ellipse ]? [ at <position> ]? || <color-interpolation-method> ] ,` , or nothing.
fn parse_radial_geometry<'i>(
    input: &mut Parser<'i>,
) -> Result<(GradientGeometry, (GradientColorSpace, HueInterpolation)), ()> {
    let prelude = input.try_parse(|input| {
        let mut shape_pos = parse_radial_shape_and_pos(input);
        let interp = input.try_parse(super::color::parse_color_interpolation_method).ok();
        if shape_pos.is_none() && interp.is_some() {
            shape_pos = parse_radial_shape_and_pos(input);
        }
        if shape_pos.is_none() && interp.is_none() {
            return Err(());
        }
        input.expect_comma().map_err(|_| ())?;
        Ok::<_, ()>((shape_pos, interp))
    });
    let (shape_pos, interp) = prelude.unwrap_or((None, None));
    let (shape, center) = shape_pos.unwrap_or((None, None));
    Ok((
        GradientGeometry::Radial {
            shape: shape.unwrap_or_default(),
            center: center.unwrap_or(BackgroundPosition::CENTER),
        },
        interp.unwrap_or_default(),
    ))
}

fn parse_radial_shape_and_pos<'i>(
    input: &mut Parser<'i>,
) -> Option<(Option<UiRadialGradientShape>, Option<BackgroundPosition>)> {
    let shape = input.try_parse(parse_radial_shape).ok();
    let center = input
        .try_parse(|input| {
            input.expect_ident_matching("at").map_err(|_| ())?;
            parse_position(input)
        })
        .ok();
    (shape.is_some() || center.is_some()).then_some((shape, center))
}

fn parse_radial_shape<'i>(input: &mut Parser<'i>) -> Result<UiRadialGradientShape, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "circle" => Ok(UiRadialGradientShape::Circle),
        "ellipse" => Ok(UiRadialGradientShape::Ellipse),
        _ => Err(()),
    }
}

/// `[ [ from <angle> ]? [ at <position> ]? || <color-interpolation-method> ] ,` , or nothing.
fn parse_conic_geometry<'i>(
    input: &mut Parser<'i>,
) -> Result<(GradientGeometry, (GradientColorSpace, HueInterpolation)), ()> {
    let prelude = input.try_parse(|input| {
        let mut from_pos = parse_conic_from_and_pos(input);
        let interp = input.try_parse(super::color::parse_color_interpolation_method).ok();
        if from_pos.is_none() && interp.is_some() {
            from_pos = parse_conic_from_and_pos(input);
        }
        if from_pos.is_none() && interp.is_none() {
            return Err(());
        }
        input.expect_comma().map_err(|_| ())?;
        Ok::<_, ()>((from_pos, interp))
    });
    let (from_pos, interp) = prelude.unwrap_or((None, None));
    let (from, center) = from_pos.unwrap_or((None, None));
    Ok((
        GradientGeometry::Conic {
            from: from.unwrap_or(Angle::ZERO),
            center: center.unwrap_or(BackgroundPosition::CENTER),
        },
        interp.unwrap_or_default(),
    ))
}

fn parse_conic_from_and_pos<'i>(input: &mut Parser<'i>) -> Option<(Option<Angle>, Option<BackgroundPosition>)> {
    let from = input
        .try_parse(|input| {
            input.expect_ident_matching("from").map_err(|_| ())?;
            crate::dimension::angle(input)
        })
        .ok();
    let center = input
        .try_parse(|input| {
            input.expect_ident_matching("at").map_err(|_| ())?;
            parse_position(input)
        })
        .ok();
    (from.is_some() || center.is_some()).then_some((from, center))
}

/// `<color-stop> [ , <color-stop> ]+`, the two-stop minimum included.
///
/// A stop written with two positions is two stops of one colour, which is how
/// CSS spells a band that starts and ends where it says: expanding it here
/// leaves one shape of stop for everything downstream.
fn parse_color_stops<'i>(input: &mut Parser<'i>, function: GradientFunction) -> Result<Vec<GradientStop>, ()> {
    let mut stops = Vec::new();
    loop {
        let color = parse_color(input)?;
        let position = input.try_parse(|i| parse_stop_position(i, function)).ok();
        let second = input.try_parse(|i| parse_stop_position(i, function)).ok();
        stops.push(GradientStop { color, position });
        if let Some(second) = second {
            stops.push(GradientStop {
                color,
                position: Some(second),
            });
        }
        if input.try_parse(|i| i.expect_comma()).is_err() {
            break;
        }
    }
    (stops.len() >= 2).then_some(stops).ok_or(())
}

/// Where along its line a stop sits, in the unit the function's line has.
fn parse_stop_position<'i>(input: &mut Parser<'i>, function: GradientFunction) -> Result<LengthPercentage, ()> {
    match function {
        GradientFunction::Linear | GradientFunction::Radial => parse_length_percentage(input),
        GradientFunction::Conic => parse_angle_percentage(input),
    }
}

/// `<angle-percentage>`, as the share of one turn it is.
///
/// A length means nothing on a line that runs around a point, so one is
/// refused here rather than stored for the rasterizer to guess at.
fn parse_angle_percentage<'i>(input: &mut Parser<'i>) -> Result<LengthPercentage, ()> {
    if let Ok(angle) = input.try_parse(crate::dimension::angle) {
        return Ok(LengthPercentage::Percent(angle.turns() * 100.0));
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Percent(percent) => Ok(LengthPercentage::Percent(percent)),
        LengthPercentage::Px(_) | LengthPercentage::Calc(_) => Err(()),
    }
}
