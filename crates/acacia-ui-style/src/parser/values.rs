use super::*;
use crate::calc;

pub(crate) fn parse_number<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    // A math function stands wherever a number does, and carries the dimension
    // it works out to: `calc(1px * 2)` is a length, so it is no number here.
    let math = input.try_parse(|input| match calc::parse(input)? {
        calc::Value::Number(number) => Ok(number),
        _ => Err(()),
    });
    if let Ok(number) = math {
        return Ok(number);
    }
    input.expect_number().map_err(|_| ())
}

pub(crate) fn parse_length_percentage_auto<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<LengthPercentageAuto, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(LengthPercentageAuto::Auto);
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(v) => Ok(LengthPercentageAuto::Px(v)),
        LengthPercentage::Percent(v) => Ok(LengthPercentageAuto::Percent(v)),
    }
}

pub(crate) fn parse_length_percentage<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<LengthPercentage, ()> {
    let math = input.try_parse(|input| match calc::parse(input)? {
        calc::Value::Px(value) => Ok(LengthPercentage::Px(value)),
        calc::Value::Percent(value) => Ok(LengthPercentage::Percent(value)),
        calc::Value::Number(_) | calc::Value::Deg(_) | calc::Value::Seconds(_) => Err(()),
    });
    if let Ok(value) = math {
        return Ok(value);
    }
    if let Ok(pct) = input.try_parse(|i| i.expect_percentage()) {
        return Ok(LengthPercentage::Percent(pct * 100.0));
    }
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension {
            value, ref unit, ..
        } if unit.eq_ignore_ascii_case("px") => Ok(LengthPercentage::Px(value)),
        Token::Number { value: 0.0, .. } => Ok(LengthPercentage::Px(0.0)),
        _ => Err(()),
    }
}

/// `row-gap` and `column-gap`: `normal | <length-percentage [0,inf]>`.
///
/// `normal` is zero for both layout modes this engine has: CSS only gives it a
/// nonzero meaning in multi-column layout, which does not exist here. Storing
/// it as zero keeps one computed value per axis, so the layout mapping never
/// re-decides what the keyword meant.
pub(crate) fn parse_gap<'i, 't>(input: &mut Parser<'i, 't>) -> Result<LengthPercentage, ()> {
    if input
        .try_parse(|i| i.expect_ident_matching("normal"))
        .is_ok()
    {
        return Ok(LengthPercentage::Px(0.0));
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(value) if value >= 0.0 => Ok(LengthPercentage::Px(value)),
        LengthPercentage::Percent(value) if value >= 0.0 => Ok(LengthPercentage::Percent(value)),
        _ => Err(()),
    }
}

/// `aspect-ratio`: `auto | <ratio>`, where `<ratio>` is `<number> [ / <number> ]?`.
///
/// The ratio is reduced to the single width-to-height number layout needs, so
/// `16 / 9` and `1.7778` are the same computed value and nothing downstream
/// divides again. Only a finite, positive ratio is a ratio: a zero or negative
/// number, or a division by zero, is degenerate and refused rather than stored
/// as a value that would make a box collapse.
///
/// CSS also allows `auto && <ratio>` for replaced elements, which layout here
/// cannot express: it is one optional ratio per box, so that form is refused
/// instead of being accepted and half-applied.
pub(crate) fn parse_aspect_ratio<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Option<f32>, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(None);
    }
    let width = parse_number(input)?;
    let height = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        parse_number(input)?
    } else {
        1.0
    };
    let ratio = width / height;
    (ratio.is_finite() && ratio > 0.0)
        .then_some(Some(ratio))
        .ok_or(())
}

pub(crate) fn parse_nonnegative_number<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    let value = parse_number(input)?;
    (value >= 0.0).then_some(value).ok_or(())
}

/// The `flex` shorthand's components: `(grow, shrink, basis)`. The caller
/// expands them into the three longhands; `flex` itself never survives
/// parsing.
pub(crate) fn parse_flex_components<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<(f32, f32, LengthPercentageAuto), ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok((0.0, 0.0, LengthPercentageAuto::Auto));
    }
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok((1.0, 1.0, LengthPercentageAuto::Auto));
    }
    if input
        .try_parse(|i| i.expect_ident_matching("initial"))
        .is_ok()
    {
        return Ok((0.0, 1.0, LengthPercentageAuto::Auto));
    }

    if let Ok(grow) = input.try_parse(parse_nonnegative_number) {
        if input.is_exhausted() {
            return Ok((grow, 1.0, LengthPercentageAuto::Percent(0.0)));
        }
        if let Ok(shrink) = input.try_parse(parse_nonnegative_number) {
            let basis = if input.is_exhausted() {
                LengthPercentageAuto::Percent(0.0)
            } else {
                parse_length_percentage_auto(input)?
            };
            return Ok((grow, shrink, basis));
        }
        let basis = parse_length_percentage_auto(input)?;
        return Ok((grow, 1.0, basis));
    }

    let basis = parse_length_percentage_auto(input)?;
    Ok((1.0, 1.0, basis))
}

pub(crate) fn parse_line_height<'i, 't>(input: &mut Parser<'i, 't>) -> Result<LineHeight, ()> {
    if input
        .try_parse(|i| i.expect_ident_matching("normal"))
        .is_ok()
    {
        return Ok(LineHeight::Normal);
    }
    if let Ok(value) = input.try_parse(parse_nonnegative_number) {
        return Ok(LineHeight::Number(value));
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(value) if value >= 0.0 => Ok(LineHeight::Px(value)),
        LengthPercentage::Percent(value) if value >= 0.0 => Ok(LineHeight::Percent(value)),
        _ => Err(()),
    }
}

pub(crate) fn parse_text_spacing<'i, 't>(input: &mut Parser<'i, 't>) -> Result<TextSpacing, ()> {
    if input
        .try_parse(|i| i.expect_ident_matching("normal"))
        .is_ok()
    {
        return Ok(TextSpacing::Normal);
    }
    // Neither spacing property has a percentage form: there is no box dimension
    // for one to resolve against.
    match parse_length_percentage(input)? {
        LengthPercentage::Px(value) => Ok(TextSpacing::Px(value)),
        LengthPercentage::Percent(_) => Err(()),
    }
}

pub(crate) fn parse_integer<'i, 't>(input: &mut Parser<'i, 't>) -> Result<i32, ()> {
    input.expect_integer().map_err(|_| ())
}

/// One axis of `overflow`. Both longhands and the shorthand parse through
/// here, so the axes accept exactly the same keywords.
pub(crate) fn parse_overflow<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Overflow, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "visible" => Ok(Overflow::Visible),
        "hidden" => Ok(Overflow::Hidden),
        "clip" => Ok(Overflow::Clip),
        "scroll" => Ok(Overflow::Scroll),
        "auto" => Ok(Overflow::Auto),
        _ => Err(()),
    }
}

/// One axis of `overscroll-behavior`. Both longhands and the shorthand parse
/// through here, so the axes accept exactly the same keywords.
pub(crate) fn parse_overscroll<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Overscroll, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "auto" => Ok(Overscroll::Auto),
        "contain" => Ok(Overscroll::Contain),
        "none" => Ok(Overscroll::None),
        _ => Err(()),
    }
}

/// `container-name: none | <custom-ident>`.
///
/// The name is kept with the letters the author wrote, because a `@container`
/// rule calls a box by the name it was given. The words a query is itself
/// written with cannot be names, or a rule could not tell the two apart.
pub(crate) fn parse_container_name<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Option<String>, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    if ident.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    if crate::media::container::is_reserved_container_name(ident) {
        return Err(());
    }
    Ok(Some(ident.as_ref().to_owned()))
}

pub(crate) fn parse_z_index<'i, 't>(input: &mut Parser<'i, 't>) -> Result<ZIndex, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(ZIndex::Auto);
    }
    input.expect_integer().map(ZIndex::Integer).map_err(|_| ())
}

pub(crate) fn parse_color<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Color, ()> {
    let token = input.next().map_err(|_| ())?;
    match token {
        Token::Hash(ref value) | Token::IDHash(ref value) => {
            let (r, g, b, a) =
                cssparser::color::parse_hash_color(value.as_bytes()).map_err(|_| ())?;
            Ok(Color {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
                a,
            })
        }
        Token::Ident(ref name) => {
            if name.eq_ignore_ascii_case("transparent") {
                return Ok(Color::TRANSPARENT);
            }
            let (r, g, b) = cssparser::color::parse_named_color(name).map_err(|_| ())?;
            Ok(Color {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
                a: 1.0,
            })
        }
        Token::Function(ref name)
            if name.eq_ignore_ascii_case("rgb") || name.eq_ignore_ascii_case("rgba") =>
        {
            input
                .parse_nested_block(|input| {
                    let r = input.expect_number()?;
                    input.try_parse(|i| i.expect_comma()).ok();
                    let g = input.expect_number()?;
                    input.try_parse(|i| i.expect_comma()).ok();
                    let b = input.expect_number()?;
                    let a = if input.try_parse(|i| i.expect_comma()).is_ok()
                        || input.try_parse(|i| i.expect_delim('/').map(|_| ())).is_ok()
                    {
                        parse_alpha_value(input)
                    } else {
                        1.0
                    };
                    Ok(Color {
                        r: r / 255.0,
                        g: g / 255.0,
                        b: b / 255.0,
                        a,
                    })
                })
                .map_err(|_: ParseError<'i, ()>| ())
        }
        Token::Function(ref name)
            if name.eq_ignore_ascii_case("hsl") || name.eq_ignore_ascii_case("hsla") =>
        {
            input
                .parse_nested_block(|input| {
                    let h = input.expect_number()?;
                    input.try_parse(|i| i.expect_comma()).ok();
                    let s = input.expect_percentage()?;
                    input.try_parse(|i| i.expect_comma()).ok();
                    let l = input.expect_percentage()?;
                    let a = if input.try_parse(|i| i.expect_comma()).is_ok()
                        || input.try_parse(|i| i.expect_delim('/').map(|_| ())).is_ok()
                    {
                        parse_alpha_value(input)
                    } else {
                        1.0
                    };
                    let (r, g, b) = hsl_to_rgb(h, s, l);
                    Ok(Color { r, g, b, a })
                })
                .map_err(|_: ParseError<'i, ()>| ())
        }
        _ => Err(()),
    }
}

/// A colour's alpha after its `,` or `/`: a number, or a percentage of
/// opaque, as CSS Color 4 allows both.
fn parse_alpha_value(input: &mut Parser<'_, '_>) -> f32 {
    input
        .try_parse(|i| i.expect_percentage())
        .or_else(|_| input.expect_number())
        .unwrap_or(1.0)
}

/// Convert HSL to RGB.
///
/// * `h` - hue in degrees (0-360)
/// * `s` - saturation as a unit value (0.0-1.0, from `expect_percentage`)
/// * `l` - lightness as a unit value (0.0-1.0, from `expect_percentage`)
///
/// Returns (r, g, b) each in 0.0-1.0.
pub(crate) fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;

    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };

    (r1 + m, g1 + m, b1 + m)
}

pub(crate) fn parse_font_family<'i, 't>(input: &mut Parser<'i, 't>) -> Result<String, ()> {
    let mut families = Vec::new();

    loop {
        families.push(parse_single_font_family(input)?);
        if input.try_parse(|i| i.expect_comma()).is_err() {
            break;
        }
    }

    if families.is_empty() {
        Err(())
    } else {
        Ok(families.join(","))
    }
}

pub(crate) fn parse_single_font_family<'i, 't>(input: &mut Parser<'i, 't>) -> Result<String, ()> {
    if let Ok(s) = input.try_parse(|i| i.expect_string_cloned()) {
        return Ok(s.as_ref().to_owned());
    }

    let first = input.expect_ident_cloned().map_err(|_| ())?;
    let mut parts = vec![first.as_ref().to_owned()];
    while let Ok(ident) = input.try_parse(|i| i.expect_ident_cloned()) {
        parts.push(ident.as_ref().to_owned());
    }
    Ok(parts.join(" "))
}

pub(crate) fn parse_font_weight<'i, 't>(input: &mut Parser<'i, 't>) -> Result<u16, ()> {
    if let Ok(ident) = input.try_parse(|i| i.expect_ident_cloned()) {
        return match ident.as_ref() {
            "normal" => Ok(400),
            "bold" => Ok(700),
            _ => Err(()),
        };
    }
    let n = input.expect_number().map_err(|_| ())?;
    if !(1.0..=1000.0).contains(&n) {
        return Err(());
    }
    Ok(n as u16)
}

/// One rule of `text-decoration-line`. The keywords are read one at a time so
/// that an ident belonging to another part of the `text-decoration` shorthand
/// ends the list instead of failing it.
#[derive(Clone, Copy)]
enum DecorationKeyword {
    Underline,
    Overline,
    LineThrough,
}

fn parse_decoration_keyword<'i, 't>(input: &mut Parser<'i, 't>) -> Result<DecorationKeyword, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.as_ref() {
        "underline" => Ok(DecorationKeyword::Underline),
        "overline" => Ok(DecorationKeyword::Overline),
        "line-through" => Ok(DecorationKeyword::LineThrough),
        _ => Err(()),
    }
}

/// CSS `text-decoration-line`: `none | [underline || overline || line-through]`.
///
/// The three rules combine in any order and none may repeat, which is what CSS's
/// `||` means. `none` stands alone.
pub(crate) fn parse_text_decoration_line<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<TextDecorationLine, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(TextDecorationLine::NONE);
    }
    let mut line = TextDecorationLine::NONE;
    while let Ok(keyword) = input.try_parse(parse_decoration_keyword) {
        let seen = match keyword {
            DecorationKeyword::Underline => &mut line.underline,
            DecorationKeyword::Overline => &mut line.overline,
            DecorationKeyword::LineThrough => &mut line.line_through,
        };
        if *seen {
            return Err(());
        }
        *seen = true;
    }
    if line.is_none() {
        return Err(());
    }
    Ok(line)
}

/// `currentcolor | <color>`, the grammar of every property whose colour may
/// defer to the element's own `color`: `text-decoration-color` and
/// `outline-color` both read it.
pub(crate) fn parse_color_or_current<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<ColorOrCurrent, ()> {
    if input
        .try_parse(|i| i.expect_ident_matching("currentcolor"))
        .is_ok()
    {
        return Ok(ColorOrCurrent::CurrentColor);
    }
    parse_color(input).map(ColorOrCurrent::Color)
}

/// CSS `outline-width`: `<length [0,inf]>`.
///
/// An outline is drawn outside the border box, where a percentage has no box
/// edge to resolve against, so this is a plain length and a percentage is
/// refused rather than silently resolved against the border box.
pub(crate) fn parse_outline_width<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    match parse_length_percentage(input)? {
        LengthPercentage::Px(px) if px >= 0.0 => Ok(px),
        _ => Err(()),
    }
}

/// CSS `outline-offset`: `<length>`.
///
/// Signed: a negative offset pulls the outline back towards the border box, and
/// far enough in it is drawn over the box's own edge.
pub(crate) fn parse_outline_offset<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    match parse_length_percentage(input)? {
        LengthPercentage::Px(px) => Ok(px),
        LengthPercentage::Percent(_) => Err(()),
    }
}

/// The engine's `scrollbar-*` lengths: `auto | <length [0,inf]>`.
///
/// A bar is no box, so a percentage has nothing to resolve against and is
/// refused.
pub(crate) fn parse_scrollbar_length<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<ScrollbarLength, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(ScrollbarLength::Auto);
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(px) if px >= 0.0 => Ok(ScrollbarLength::Px(px)),
        _ => Err(()),
    }
}

/// The engine's `scrollbar-*` colours: `auto | <color>`.
pub(crate) fn parse_scrollbar_color<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<ScrollbarColor, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(ScrollbarColor::Auto);
    }
    parse_color(input).map(ScrollbarColor::Color)
}

/// `placeholder-color`: `auto | <color>`.
pub(crate) fn parse_placeholder_color<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<PlaceholderColor, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(PlaceholderColor::Auto);
    }
    parse_color(input).map(PlaceholderColor::Color)
}

/// CSS `outline-style`: `none | solid | dotted | dashed`.
///
/// The registry row publishes the same spellings for the editor; this is the
/// one place they are mapped to values, and the form the `outline` shorthand
/// reads, which needs a parser it can rewind past.
pub(crate) fn parse_outline_style<'i, 't>(input: &mut Parser<'i, 't>) -> Result<OutlineStyle, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.as_ref() {
        "none" => Ok(OutlineStyle::None),
        "solid" => Ok(OutlineStyle::Solid),
        "dotted" => Ok(OutlineStyle::Dotted),
        "dashed" => Ok(OutlineStyle::Dashed),
        _ => Err(()),
    }
}

/// CSS `text-decoration-style`: `solid | double | dotted | dashed | wavy`.
///
/// The registry row parses the same list; this is the form the `text-decoration`
/// shorthand reads, which needs a parser it can rewind past.
pub(crate) fn parse_text_decoration_style<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<TextDecorationStyle, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.as_ref() {
        "solid" => Ok(TextDecorationStyle::Solid),
        "double" => Ok(TextDecorationStyle::Double),
        "dotted" => Ok(TextDecorationStyle::Dotted),
        "dashed" => Ok(TextDecorationStyle::Dashed),
        "wavy" => Ok(TextDecorationStyle::Wavy),
        _ => Err(()),
    }
}

/// CSS `text-decoration-thickness`: `auto | <length>`.
///
/// A percentage has no form here: CSS resolves one against the font size, which
/// `auto` already follows through the font's own thickness.
pub(crate) fn parse_text_decoration_thickness<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<TextDecorationThickness, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(TextDecorationThickness::Auto);
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(value) if value >= 0.0 => Ok(TextDecorationThickness::Px(value)),
        _ => Err(()),
    }
}
