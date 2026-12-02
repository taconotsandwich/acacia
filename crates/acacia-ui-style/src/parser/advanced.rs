use super::*;
/// `<grid-line> [ / <grid-line> ]?`, one grid item's area on one axis.
///
/// Omitting the second line leaves the end edge `auto`, which CSS reads as one
/// track from the start edge, and lets `grid-column: auto` say the whole axis
/// is up to automatic placement.
pub(crate) fn parse_grid_line<'i>(input: &mut Parser<'i>) -> Result<GridLine, ()> {
    let start = parse_grid_line_value(input)?;
    let end = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        parse_grid_line_value(input)?
    } else {
        None
    };
    Ok(GridLine { start, end })
}

/// `auto | <integer>`, one edge of a grid item's area. `auto` is [`None`].
///
/// Grid lines are numbered from 1 at the start of the explicit grid and -1 at
/// its end, so there is no line 0 and no fractional line: both are refused
/// rather than silently rounded into a line the author did not write.
pub(crate) fn parse_grid_line_value<'i>(input: &mut Parser<'i>) -> Result<Option<i16>, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(None);
    }
    let line = input.expect_integer().map_err(|_| ())?;
    i16::try_from(line).ok().filter(|line| *line != 0).map(Some).ok_or(())
}

/// `row | column | dense | row dense | column dense`.
///
/// `dense` alone is row-dense: CSS states the axis and the packing separately,
/// and an omitted axis is the initial `row`.
pub(crate) fn parse_grid_auto_flow<'i>(input: &mut Parser<'i>) -> Result<GridAutoFlow, ()> {
    let column = {
        let ident = input.expect_ident().map_err(|_| ())?;
        match ident.to_ascii_lowercase().as_str() {
            "row" => false,
            "column" => true,
            "dense" => return Ok(GridAutoFlow::RowDense),
            _ => return Err(()),
        }
    };
    let dense = input.try_parse(|i| i.expect_ident_matching("dense")).is_ok();
    Ok(match (column, dense) {
        (false, false) => GridAutoFlow::Row,
        (false, true) => GridAutoFlow::RowDense,
        (true, false) => GridAutoFlow::Column,
        (true, true) => GridAutoFlow::ColumnDense,
    })
}

/// `touch-action`: `auto`, `none`, `manipulation`, or the single permissions
/// `pan-x`, `pan-y` and `pinch-zoom` in that order. The order is what makes
/// the accepted set exactly the ten spellings the row publishes: `pan-y pan-x`
/// names the same permissions as `pan-x pan-y` and is refused rather than
/// silently normalized into it.
pub(crate) fn parse_touch_action<'i>(input: &mut Parser<'i>) -> Result<TouchAction, ()> {
    let mut next = {
        let ident = input.expect_ident().map_err(|_| ())?;
        match ident.to_ascii_lowercase().as_str() {
            "auto" => return Ok(TouchAction::Auto),
            "none" => return Ok(TouchAction::None),
            "manipulation" => return Ok(TouchAction::Manipulation),
            other => Some(other.to_owned()),
        }
    };
    let (mut pan_x, mut pan_y, mut pinch) = (false, false, false);
    let mut previous: Option<u8> = None;
    while let Some(name) = next {
        let rank = match name.as_str() {
            "pan-x" => 0,
            "pan-y" => 1,
            "pinch-zoom" => 2,
            _ => return Err(()),
        };
        if previous.is_some_and(|seen| rank <= seen) {
            return Err(());
        }
        previous = Some(rank);
        match rank {
            0 => pan_x = true,
            1 => pan_y = true,
            _ => pinch = true,
        }
        next = input
            .try_parse(|input| input.expect_ident().map(|ident| ident.to_ascii_lowercase()))
            .ok();
    }
    Ok(match (pan_x, pan_y, pinch) {
        (true, false, false) => TouchAction::PanX,
        (false, true, false) => TouchAction::PanY,
        (false, false, true) => TouchAction::PinchZoom,
        (true, true, false) => TouchAction::PanXPanY,
        (true, false, true) => TouchAction::PanXPinchZoom,
        (false, true, true) => TouchAction::PanYPinchZoom,
        _ => TouchAction::PanXPanYPinchZoom,
    })
}

/// `none | <url>`: an image named by a catalog key, with `none` as the key no
/// catalog holds.
///
/// This is the whole of `border-image-source`, and the url half of
/// `background-image`. It is deliberately not the whole of `background-image`:
/// a border image cannot be a gradient here, so offering it the gradient
/// grammar would accept CSS the paint path has nowhere to draw.
/// `none | <url> | <string> | asset("<uuid>")`: an authored material reference.
enum AssetOrUrlSource {
    None,
    Url(String),
    Asset(acacia_core::AssetId),
}

fn parse_asset_or_url_source<'i>(input: &mut Parser<'i>) -> Result<AssetOrUrlSource, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(AssetOrUrlSource::None);
    }
    if let Ok(id) = input.try_parse(|i| {
        i.expect_function_matching("asset").map_err(|_| ())?;
        i.parse_nested_block(|inner| {
            let text = inner.expect_ident_or_string()?;
            text.as_ref()
                .parse::<acacia_core::AssetId>()
                .map_err(|_| ParseError::custom(()))
        })
        .map_err(|_: ParseError<()>| ())
    }) {
        return Ok(AssetOrUrlSource::Asset(id));
    }
    parse_image_url(input).map(|url| {
        if url.is_empty() {
            AssetOrUrlSource::None
        } else {
            AssetOrUrlSource::Url(url)
        }
    })
}

pub(crate) fn parse_material_source<'i>(input: &mut Parser<'i>) -> Result<MaterialSource, ()> {
    match parse_asset_or_url_source(input)? {
        AssetOrUrlSource::None => Ok(MaterialSource::None),
        AssetOrUrlSource::Url(url) => Ok(MaterialSource::Url(url)),
        AssetOrUrlSource::Asset(id) => Ok(MaterialSource::Asset(id)),
    }
}

/// `none | ( <url> | <string> | asset("<uuid>") ) [ <volume> ]?`: declarative UI audio cue.
pub(crate) fn parse_audio_cue<'i>(input: &mut Parser<'i>) -> Result<crate::property::AudioCue, ()> {
    let cue = match parse_asset_or_url_source(input)? {
        AssetOrUrlSource::None => return Ok(crate::property::AudioCue::NONE),
        AssetOrUrlSource::Url(url) => crate::property::AudioCue::url(url),
        AssetOrUrlSource::Asset(id) => crate::property::AudioCue::asset(id),
    };
    if let Ok(volume) = input.try_parse(parse_audio_cue_volume) {
        Ok(cue.with_volume(volume))
    } else {
        Ok(cue)
    }
}

/// Finite non-negative linear gain multiplier for `audio-cue-volume` and cue gain.
pub(crate) fn parse_audio_cue_volume<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    let value = super::values::parse_number(input)?;
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(())
    }
}

/// Parse one custom material property CSS value (`material-<prop>: <value>`) into `acacia_value::Value`.
pub(crate) fn parse_material_property_css(css: &str) -> Result<acacia_value::Value, ()> {
    let mut input = Parser::new(css);
    let value = parse_material_property_input(&mut input)?;
    input.expect_exhausted().map_err(|_| ())?;
    Ok(value)
}

fn parse_material_property_input<'i>(input: &mut Parser<'i>) -> Result<acacia_value::Value, ()> {
    if let Ok(flag) = input.try_parse(|i| {
        let ident = i.expect_ident().map_err(|_| ())?;
        let parsed = if ident.eq_ignore_ascii_case("true") {
            true
        } else if ident.eq_ignore_ascii_case("false") {
            false
        } else {
            return Err(());
        };
        i.expect_exhausted().map_err(|_| ())?;
        Ok(acacia_value::Value::Bool(parsed))
    }) {
        return Ok(flag);
    }
    if let Ok(url) = input.try_parse(|i| -> Result<String, ()> {
        let parsed = parse_image_url(i)?;
        i.expect_exhausted().map_err(|_| ())?;
        Ok(parsed)
    }) {
        return Ok(acacia_value::Value::String(url));
    }
    if let Ok(vec_val) = input.try_parse(parse_material_vector_fn) {
        return Ok(vec_val);
    }
    if let Ok(color) = input.try_parse(|i| -> Result<Color, ()> {
        let c = crate::parser::values::parse_color(i)?;
        i.expect_exhausted().map_err(|_| ())?;
        Ok(c)
    }) {
        return Ok(acacia_value::Value::Color(acacia_core::Color::new(
            color.r, color.g, color.b, color.a,
        )));
    }
    let first = crate::parser::values::parse_number(input)?;
    let mut nums = vec![first];
    while nums.len() < 4 {
        let Ok(next) = input.try_parse(crate::parser::values::parse_number) else {
            break;
        };
        nums.push(next);
    }
    Ok(match nums.as_slice() {
        [x] => acacia_value::Value::from_f32(*x),
        [x, y] => acacia_value::Value::Vec2(glam::Vec2::new(*x, *y)),
        [x, y, z] => acacia_value::Value::Vec3(glam::Vec3::new(*x, *y, *z)),
        [x, y, z, w] => acacia_value::Value::Vec4(glam::Vec4::new(*x, *y, *z, *w)),
        _ => return Err(()),
    })
}

fn parse_material_vector_fn<'i>(input: &mut Parser<'i>) -> Result<acacia_value::Value, ()> {
    let fn_name = input.expect_function().map_err(|_| ())?.as_ref().to_ascii_lowercase();
    let expected = match fn_name.as_str() {
        "vec2" => 2,
        "vec3" => 3,
        "vec4" => 4,
        _ => return Err(()),
    };
    let nums = input
        .parse_nested_block(|inner| {
            let mut out = Vec::with_capacity(expected);
            for idx in 0..expected {
                if idx > 0 {
                    let _ = inner.try_parse(|i| i.expect_comma());
                }
                let n = crate::parser::values::parse_number(inner).map_err(|()| ParseError::custom(()))?;
                out.push(n);
            }
            inner.expect_exhausted()?;
            Ok(out)
        })
        .map_err(|_: ParseError<()>| ())?;
    Ok(match nums.as_slice() {
        [x, y] => acacia_value::Value::Vec2(glam::Vec2::new(*x, *y)),
        [x, y, z] => acacia_value::Value::Vec3(glam::Vec3::new(*x, *y, *z)),
        [x, y, z, w] => acacia_value::Value::Vec4(glam::Vec4::new(*x, *y, *z, *w)),
        _ => return Err(()),
    })
}

pub(crate) fn parse_image_url<'i>(input: &mut Parser<'i>) -> Result<String, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(String::new());
    }
    if let Ok(url) = input.try_parse(|i| i.expect_url_or_string()) {
        return Ok(url.as_ref().to_owned());
    }
    input.expect_function_matching("url").map_err(|_| ())?;
    input
        .parse_nested_block(|inner| {
            inner
                .expect_url_or_string()
                .map(|u| u.as_ref().to_owned())
                .map_err(|e| e.into())
        })
        .map_err(|_: ParseError<()>| ())
}

/// `[ <url> [ <x> <y> ]? , ]? <keyword>`: the shape the pointer takes, or a
/// picture named by a catalog key and the shape to take while it cannot be
/// drawn.
///
/// CSS allows a list of pictures; a window tries one, so a second is refused
/// rather than silently never tried. The hotspot is two non-negative numbers
/// of picture pixels, and the fallback is a keyword because it is what shows
/// when no picture can.
pub(crate) fn parse_cursor<'i>(input: &mut Parser<'i>) -> Result<Cursor, ()> {
    let Ok(url) = input.try_parse(|i| i.expect_url().map(|url| url.as_ref().to_owned())) else {
        return parse_cursor_keyword(input);
    };
    let hotspot = input
        .try_parse(|i| {
            let mut coordinate = || match i.expect_number() {
                Ok(value) if value >= 0.0 && value.is_finite() => Ok(value),
                _ => Err(()),
            };
            Ok::<_, ()>([coordinate()?, coordinate()?])
        })
        .ok();
    input.expect_comma().map_err(|_| ())?;
    Ok(Cursor::Image(CursorImage {
        url,
        hotspot,
        fallback: Box::new(parse_cursor_keyword(input)?),
    }))
}

fn parse_cursor_keyword<'i>(input: &mut Parser<'i>) -> Result<Cursor, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    Cursor::KEYWORDS
        .into_iter()
        .find(|(spelling, _)| ident.eq_ignore_ascii_case(spelling))
        .map(|(_, shape)| shape)
        .ok_or(())
}

/// `none | <string> | attr(<ident>)`: what a derived box holds.
///
/// The three answers are the three a box can be given: no box, a box holding
/// the text the author wrote, and a box holding what the document gave one
/// attribute of the owner. `attr()` names the attribute here and is read
/// later, against the element the rule was written on, because the parser has
/// no element. Anything else -- a counter, an image, a list of pieces -- is
/// refused, so a rule asking for one is dropped with a diagnostic instead of
/// deriving a box that shows something other than what was asked for.
pub(crate) fn parse_content<'i>(input: &mut Parser<'i>) -> Result<GeneratedContent, ()> {
    if let Ok(text) = input.try_parse(|i| i.expect_string().map(|text| text.as_ref().to_owned())) {
        return Ok(GeneratedContent::Text(text));
    }
    if input.try_parse(|i| i.expect_function_matching("attr")).is_ok() {
        let name = input
            .parse_nested_block(|inner| {
                inner
                    .expect_ident()
                    .map(|name| name.as_ref().to_owned())
                    .map_err(|error| error.into())
            })
            .map_err(|_: ParseError<()>| ())?;
        return Ok(GeneratedContent::Attr(name));
    }
    input
        .expect_ident_matching("none")
        .map(|()| GeneratedContent::None)
        .map_err(|_| ())
}

pub(crate) fn parse_background_size<'i>(input: &mut Parser<'i>) -> Result<BackgroundSize, ()> {
    let size = parse_background_size_inner(input)?;
    background_value_complete(input).then_some(size).ok_or(())
}

pub(crate) fn parse_background_size_inner<'i>(input: &mut Parser<'i>) -> Result<BackgroundSize, ()> {
    if input.try_parse(|i| i.expect_ident_matching("cover")).is_ok() {
        Ok(BackgroundSize::Cover)
    } else if input.try_parse(|i| i.expect_ident_matching("contain")).is_ok() {
        Ok(BackgroundSize::Contain)
    } else {
        let width = parse_background_size_value(input)?;
        let height = input
            .try_parse(parse_background_size_value)
            .unwrap_or(BackgroundSizeValue::Auto);
        Ok(BackgroundSize::Explicit { width, height })
    }
}

fn parse_background_size_value<'i>(input: &mut Parser<'i>) -> Result<BackgroundSizeValue, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(BackgroundSizeValue::Auto);
    }
    let value = parse_length_percentage(input)?;
    match value {
        LengthPercentage::Px(value) | LengthPercentage::Percent(value) if value < 0.0 => Err(()),
        _ => Ok(BackgroundSizeValue::Length(value)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum BackgroundPositionToken {
    Left,
    Right,
    Top,
    Bottom,
    Center,
    Value(LengthPercentage),
}

impl BackgroundPositionToken {
    fn is_horizontal_edge(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    fn is_vertical_edge(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }
}

pub(crate) fn parse_background_position<'i>(input: &mut Parser<'i>) -> Result<BackgroundPosition, ()> {
    let position = parse_position(input)?;
    background_value_complete(input).then_some(position).ok_or(())
}

/// `<position>`: the same grammar `background-position` is, read as one value
/// inside a larger one.
///
/// The property stands alone and so may check that nothing follows it; a
/// radial gradient's `at <position>` is followed by the rest of the gradient,
/// so the check is the property's rather than the grammar's.
pub(crate) fn parse_position<'i>(input: &mut Parser<'i>) -> Result<BackgroundPosition, ()> {
    let mut tokens = Vec::with_capacity(4);
    while tokens.len() < 5 {
        let Ok(token) = input.try_parse(parse_background_position_token) else {
            break;
        };
        tokens.push(token);
    }
    match tokens.as_slice() {
        [] => Err(()),
        [token] => parse_one_background_position(*token),
        [first, second] => parse_two_background_positions(*first, *second),
        [..] if tokens.len() <= 4 => parse_edge_offset_background_position(&tokens),
        _ => Err(()),
    }
}

fn parse_background_position_token<'i>(input: &mut Parser<'i>) -> Result<BackgroundPositionToken, ()> {
    if let Ok(ident) = input.try_parse(|i| i.expect_ident().map(|value| value.to_ascii_lowercase())) {
        return match ident.as_str() {
            "left" => Ok(BackgroundPositionToken::Left),
            "right" => Ok(BackgroundPositionToken::Right),
            "top" => Ok(BackgroundPositionToken::Top),
            "bottom" => Ok(BackgroundPositionToken::Bottom),
            "center" => Ok(BackgroundPositionToken::Center),
            _ => Err(()),
        };
    }
    parse_length_percentage(input).map(BackgroundPositionToken::Value)
}

fn centered_axis() -> BackgroundPositionAxis {
    BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0))
}

fn positioned_axis(value: LengthPercentage) -> BackgroundPositionAxis {
    BackgroundPositionAxis::Offset(value)
}

fn horizontal_keyword(token: BackgroundPositionToken) -> Option<BackgroundPositionAxis> {
    match token {
        BackgroundPositionToken::Left => Some(BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0))),
        BackgroundPositionToken::Right => Some(BackgroundPositionAxis::Offset(LengthPercentage::Percent(100.0))),
        BackgroundPositionToken::Center => Some(centered_axis()),
        _ => None,
    }
}

fn vertical_keyword(token: BackgroundPositionToken) -> Option<BackgroundPositionAxis> {
    match token {
        BackgroundPositionToken::Top => Some(BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0))),
        BackgroundPositionToken::Bottom => Some(BackgroundPositionAxis::Offset(LengthPercentage::Percent(100.0))),
        BackgroundPositionToken::Center => Some(centered_axis()),
        _ => None,
    }
}

fn parse_one_background_position(token: BackgroundPositionToken) -> Result<BackgroundPosition, ()> {
    if token.is_vertical_edge() {
        return Ok(BackgroundPosition {
            x: centered_axis(),
            y: vertical_keyword(token).ok_or(())?,
        });
    }
    let x = match token {
        BackgroundPositionToken::Value(value) => positioned_axis(value),
        _ => horizontal_keyword(token).ok_or(())?,
    };
    Ok(BackgroundPosition { x, y: centered_axis() })
}

fn parse_two_background_positions(
    first: BackgroundPositionToken,
    second: BackgroundPositionToken,
) -> Result<BackgroundPosition, ()> {
    if first.is_vertical_edge() || second.is_horizontal_edge() {
        let x = match second {
            BackgroundPositionToken::Value(value) => positioned_axis(value),
            _ => horizontal_keyword(second).ok_or(())?,
        };
        let y = match first {
            BackgroundPositionToken::Value(value) => positioned_axis(value),
            _ => vertical_keyword(first).ok_or(())?,
        };
        return Ok(BackgroundPosition { x, y });
    }

    let x = match first {
        BackgroundPositionToken::Value(value) => positioned_axis(value),
        _ => horizontal_keyword(first).ok_or(())?,
    };
    let y = match second {
        BackgroundPositionToken::Value(value) => positioned_axis(value),
        _ => vertical_keyword(second).ok_or(())?,
    };
    Ok(BackgroundPosition { x, y })
}

fn parse_edge_offset_background_position(tokens: &[BackgroundPositionToken]) -> Result<BackgroundPosition, ()> {
    let mut x = None;
    let mut y = None;
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        if token.is_horizontal_edge() || token.is_vertical_edge() {
            let offset = match tokens.get(index + 1) {
                Some(BackgroundPositionToken::Value(value)) => {
                    index += 1;
                    *value
                }
                _ => LengthPercentage::Px(0.0),
            };
            let axis = match token {
                BackgroundPositionToken::Left | BackgroundPositionToken::Top => BackgroundPositionAxis::Start(offset),
                BackgroundPositionToken::Right | BackgroundPositionToken::Bottom => BackgroundPositionAxis::End(offset),
                _ => unreachable!(),
            };
            let slot = if token.is_horizontal_edge() { &mut x } else { &mut y };
            if slot.replace(axis).is_some() {
                return Err(());
            }
        } else if token == BackgroundPositionToken::Center {
            if x.is_none() {
                x = Some(centered_axis());
            } else if y.is_none() {
                y = Some(centered_axis());
            } else {
                return Err(());
            }
        } else if let BackgroundPositionToken::Value(value) = token {
            let slot = if x.is_none() { &mut x } else { &mut y };
            if slot.replace(positioned_axis(value)).is_some() {
                return Err(());
            }
        }
        index += 1;
    }
    Ok(BackgroundPosition {
        x: x.unwrap_or_else(centered_axis),
        y: y.unwrap_or_else(centered_axis),
    })
}

pub(crate) fn parse_background_repeat<'i>(input: &mut Parser<'i>) -> Result<BackgroundRepeat, ()> {
    let repeat = parse_background_repeat_inner(input)?;
    background_value_complete(input).then_some(repeat).ok_or(())
}

pub(crate) fn parse_background_repeat_inner<'i>(input: &mut Parser<'i>) -> Result<BackgroundRepeat, ()> {
    if input.try_parse(|i| i.expect_ident_matching("repeat-x")).is_ok() {
        Ok(BackgroundRepeat {
            x: UiBackgroundRepeatStyle::Repeat,
            y: UiBackgroundRepeatStyle::NoRepeat,
        })
    } else if input.try_parse(|i| i.expect_ident_matching("repeat-y")).is_ok() {
        Ok(BackgroundRepeat {
            x: UiBackgroundRepeatStyle::NoRepeat,
            y: UiBackgroundRepeatStyle::Repeat,
        })
    } else {
        let x = parse_background_repeat_style(input)?;
        let y = input.try_parse(parse_background_repeat_style).unwrap_or(x);
        Ok(BackgroundRepeat { x, y })
    }
}

fn parse_background_repeat_style<'i>(input: &mut Parser<'i>) -> Result<UiBackgroundRepeatStyle, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "repeat" => Ok(UiBackgroundRepeatStyle::Repeat),
        "no-repeat" => Ok(UiBackgroundRepeatStyle::NoRepeat),
        "space" => Ok(UiBackgroundRepeatStyle::Space),
        "round" => Ok(UiBackgroundRepeatStyle::Round),
        _ => Err(()),
    }
}

fn background_value_complete<'i>(input: &mut Parser<'i>) -> bool {
    if input.is_exhausted() {
        return true;
    }
    let state = input.state();
    let only_important = input.try_parse(cssparser::parse_important).is_ok() && input.is_exhausted();
    input.reset(&state);
    only_important
}

pub(crate) fn parse_box_shadow<'i>(input: &mut Parser<'i>) -> Result<Vec<BoxShadow>, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(Vec::new());
    }
    let mut shadows = Vec::new();
    loop {
        let shadow = parse_single_box_shadow(input)?;
        shadows.push(shadow);
        if input.try_parse(|i| i.expect_comma()).is_err() {
            break;
        }
    }
    Ok(shadows)
}

pub(crate) fn parse_single_box_shadow<'i>(input: &mut Parser<'i>) -> Result<BoxShadow, ()> {
    let inset = input.try_parse(|i| i.expect_ident_matching("inset")).is_ok();

    let offset_x = parse_px_value(input)?;
    let offset_y = parse_px_value(input)?;
    let blur_radius = input.try_parse(parse_px_value).unwrap_or(0.0);
    let spread_radius = input.try_parse(parse_px_value).unwrap_or(0.0);
    let color = input.try_parse(parse_color).unwrap_or(Color::BLACK);

    Ok(BoxShadow {
        offset_x,
        offset_y,
        blur_radius,
        spread_radius,
        color,
        inset,
    })
}

pub(crate) fn parse_px_value<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension { value, ref unit, .. } if unit.eq_ignore_ascii_case("px") => Ok(value),
        Token::Number { value: 0.0, .. } => Ok(0.0),
        _ => Err(()),
    }
}
