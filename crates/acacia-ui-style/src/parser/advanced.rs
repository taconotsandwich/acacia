use super::*;
/// `<grid-line> [ / <grid-line> ]?`, one grid item's area on one axis.
pub(crate) fn parse_grid_line<'i>(input: &mut Parser<'i>) -> Result<GridPlacementSpec, ()> {
    let start = parse_grid_line_value(input)?;
    let end = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        parse_grid_line_value(input)?
    } else {
        GridEdge::Auto
    };
    Ok(GridPlacementSpec { start, end })
}

/// One edge of a CSS `<grid-line>` declaration:
/// `auto | <custom-ident> | <integer> && <custom-ident>? | span && [ <integer> || <custom-ident> ]`.
pub(crate) fn parse_grid_line_value<'i>(input: &mut Parser<'i>) -> Result<GridEdge, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(GridEdge::Auto);
    }
    let mut span = false;
    let mut number: Option<i16> = None;
    let mut name: Option<String> = None;
    while !input.is_exhausted() {
        let state = input.state();
        if input.try_parse(|i| i.expect_delim('/')).is_ok() {
            input.reset(&state);
            break;
        }
        let Ok(token) = input.next() else {
            break;
        };
        match token {
            Token::Ident(ident) => {
                if ident.eq_ignore_ascii_case("span") {
                    if span {
                        return Err(());
                    }
                    span = true;
                } else if matches!(
                    ident.to_ascii_lowercase().as_str(),
                    "auto" | "inherit" | "initial" | "unset" | "revert" | "default"
                ) || name.is_some()
                {
                    return Err(());
                } else {
                    name = Some(ident.as_ref().to_owned());
                }
            }
            Token::Number {
                int_value: Some(value), ..
            } if *value != 0 => {
                if number.is_some() {
                    return Err(());
                }
                number = Some(i16::try_from(*value).map_err(|_| ())?);
            }
            _ => return Err(()),
        }
    }
    match (span, number, name) {
        (true, Some(n), None) if n > 0 => Ok(GridEdge::Span(n as u16)),
        (true, None, Some(name)) => Ok(GridEdge::NamedSpan { count: 1, name }),
        (true, Some(n), Some(name)) if n > 0 => Ok(GridEdge::NamedSpan { count: n as u16, name }),
        (false, Some(n), None) => Ok(GridEdge::Line(n)),
        (false, None, Some(name)) => Ok(GridEdge::Named(name)),
        (false, Some(index), Some(name)) => Ok(GridEdge::NamedLine { index, name }),
        _ => Err(()),
    }
}

/// `none | <string>+`: CSS `grid-template-areas`.
pub(crate) fn parse_grid_template_areas<'i>(input: &mut Parser<'i>) -> Result<GridTemplateAreas, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(GridTemplateAreas::default());
    }
    let mut rows = Vec::new();
    while !input.is_exhausted() {
        let raw = input.expect_string().map_err(|_| ())?.as_ref().to_owned();
        rows.push(parse_grid_area_row(&raw)?);
    }
    build_grid_template_areas(rows)
}

pub(crate) fn parse_grid_area_row(raw: &str) -> Result<Vec<Option<String>>, ()> {
    let mut cells = Vec::new();
    for token in raw.split_ascii_whitespace() {
        if token.bytes().all(|b| b == b'.') {
            cells.push(None);
        } else if token.chars().next().is_some_and(|c| !c.is_ascii_digit())
            && token
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || !c.is_ascii())
        {
            cells.push(Some(token.to_owned()));
        } else {
            return Err(());
        }
    }
    if cells.is_empty() { Err(()) } else { Ok(cells) }
}

pub(crate) fn build_grid_template_areas(rows: Vec<Vec<Option<String>>>) -> Result<GridTemplateAreas, ()> {
    let Some(first) = rows.first() else {
        return Err(());
    };
    let cols = first.len();
    if cols == 0 || rows.iter().any(|row| row.len() != cols) {
        return Err(());
    }
    let mut bounds: std::collections::BTreeMap<&str, (usize, usize, usize, usize, usize)> =
        std::collections::BTreeMap::new();
    for (r, row) in rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if let Some(name) = cell.as_deref() {
                let entry = bounds.entry(name).or_insert((r, r, c, c, 0));
                entry.0 = entry.0.min(r);
                entry.1 = entry.1.max(r);
                entry.2 = entry.2.min(c);
                entry.3 = entry.3.max(c);
                entry.4 += 1;
            }
        }
    }
    for (name, (r0, r1, c0, c1, count)) in bounds {
        if count != (r1 - r0 + 1) * (c1 - c0 + 1) {
            return Err(());
        }
        for row in &rows[r0..=r1] {
            if row[c0..=c1].iter().any(|cell| cell.as_deref() != Some(name)) {
                return Err(());
            }
        }
    }
    Ok(GridTemplateAreas(rows))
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

/// `touch-action`: `auto`, `none`, `manipulation`, or any subset of `pan-x`,
/// `pan-y`, and `pinch-zoom` in any order without duplicates.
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
    while let Some(name) = next {
        let flag = match name.as_str() {
            "pan-x" => &mut pan_x,
            "pan-y" => &mut pan_y,
            "pinch-zoom" => &mut pinch,
            _ => return Err(()),
        };
        if *flag {
            return Err(());
        }
        *flag = true;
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
/// `none | <url> | <string> | url("asset:<uuid>")`: an authored material reference.
enum AssetOrUrlSource {
    None,
    Url(String),
    Asset(acacia_core::AssetId),
}

fn parse_asset_or_url_source<'i>(input: &mut Parser<'i>) -> Result<AssetOrUrlSource, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(AssetOrUrlSource::None);
    }
    let url = parse_image_url(input)?;
    if url.is_empty() {
        return Ok(AssetOrUrlSource::None);
    }
    if let Some((scheme, rest)) = url.split_once(':')
        && scheme.eq_ignore_ascii_case("asset")
    {
        return rest
            .parse::<acacia_core::AssetId>()
            .map(AssetOrUrlSource::Asset)
            .map_err(|_| ());
    }
    Ok(AssetOrUrlSource::Url(url))
}

pub(crate) fn parse_material_source<'i>(input: &mut Parser<'i>) -> Result<MaterialSource, ()> {
    match parse_asset_or_url_source(input)? {
        AssetOrUrlSource::None => Ok(MaterialSource::None),
        AssetOrUrlSource::Url(url) => Ok(MaterialSource::Url(url)),
        AssetOrUrlSource::Asset(id) => Ok(MaterialSource::Asset(id)),
    }
}

/// `none | ( <url> | <string> | url("asset:<uuid>") ) [ <volume> ]?`: declarative UI audio cue.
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

/// Finite non-negative linear gain multiplier for `-acacia-audio-cue-volume` and cue gain.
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
        let c = crate::parser::color::parse_color(i)?;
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

/// `normal | none | [ <string> | attr(<ident>) ]+`: what a derived box holds.
pub(crate) fn parse_content<'i>(input: &mut Parser<'i>) -> Result<GeneratedContent, ()> {
    if input
        .try_parse(|i| {
            i.expect_ident_matching("normal").map_err(|_| ())?;
            if i.is_exhausted() { Ok(()) } else { Err(()) }
        })
        .is_ok()
    {
        return Ok(GeneratedContent::Normal);
    }
    if input
        .try_parse(|i| {
            i.expect_ident_matching("none").map_err(|_| ())?;
            if i.is_exhausted() { Ok(()) } else { Err(()) }
        })
        .is_ok()
    {
        return Ok(GeneratedContent::None);
    }
    let mut parts = Vec::new();
    while !input.is_exhausted() {
        if let Ok(text) = input.try_parse(|i| i.expect_string().map(|text| text.as_ref().to_owned())) {
            parts.push(GeneratedContentPart::Text(text));
        } else if input.try_parse(|i| i.expect_function_matching("attr")).is_ok() {
            let name = input
                .parse_nested_block(|inner| {
                    inner
                        .expect_ident()
                        .map(|name| name.as_ref().to_owned())
                        .map_err(|error| error.into())
                })
                .map_err(|_: ParseError<()>| ())?;
            parts.push(GeneratedContentPart::Attr(name));
        } else {
            return Err(());
        }
    }
    match parts.len() {
        0 => Err(()),
        1 => Ok(match parts.pop().unwrap() {
            GeneratedContentPart::Text(text) => GeneratedContent::Text(text),
            GeneratedContentPart::Attr(name) => GeneratedContent::Attr(name),
        }),
        _ => Ok(GeneratedContent::Parts(parts)),
    }
}

pub(crate) fn parse_background_size<'i>(input: &mut Parser<'i>) -> Result<BackgroundSize, ()> {
    let size = parse_background_size_inner(input)?;
    background_value_complete(input).then_some(size).ok_or(())
}

pub(crate) fn parse_background_size_list<'i>(input: &mut Parser<'i>) -> Result<Vec<BackgroundSize>, ()> {
    parse_comma_list(input, parse_background_size_inner)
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
    fn is_vertical_edge(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }
}

/// `object-position` and `mask-position`: a `<position>` standing alone.
pub(crate) fn parse_standalone_position<'i>(input: &mut Parser<'i>) -> Result<BackgroundPosition, ()> {
    let position = parse_position(input)?;
    background_value_complete(input).then_some(position).ok_or(())
}

pub(crate) fn parse_background_position_list<'i>(input: &mut Parser<'i>) -> Result<Vec<BackgroundPosition>, ()> {
    parse_comma_list(input, parse_bg_position)
}

/// `<bg-position>` (CSS Backgrounds 3 § 2.6): every `<position>`, and the
/// three-value forms the background properties alone keep.
pub(crate) fn parse_bg_position<'i>(input: &mut Parser<'i>) -> Result<BackgroundPosition, ()> {
    match position_tokens(input).as_slice() {
        [a, b, c] => parse_three_background_positions(*a, *b, *c),
        tokens => position_from(tokens),
    }
}

/// `<position>` (CSS Values 4 § 8.3): one, two or four values, read as one
/// value inside a larger one.
///
/// A property that is only a position may check that nothing follows it; a
/// radial gradient's `at <position>` is followed by the rest of the gradient,
/// so the check is the property's rather than the grammar's.
pub(crate) fn parse_position<'i>(input: &mut Parser<'i>) -> Result<BackgroundPosition, ()> {
    position_from(&position_tokens(input))
}

/// The keywords and offsets a position is written as, up to one more than
/// the longest form so that an overlong one is refused rather than cut short.
fn position_tokens<'i>(input: &mut Parser<'i>) -> Vec<BackgroundPositionToken> {
    let mut tokens = Vec::with_capacity(4);
    while tokens.len() < 5 {
        let Ok(token) = input.try_parse(parse_background_position_token) else {
            break;
        };
        tokens.push(token);
    }
    tokens
}

fn position_from(tokens: &[BackgroundPositionToken]) -> Result<BackgroundPosition, ()> {
    match tokens {
        [token] => parse_one_background_position(*token),
        [first, second] => parse_two_background_positions(*first, *second),
        [a, b, c, d] => parse_four_background_positions(*a, *b, *c, *d),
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

/// Two-value `<position>` (CSS Values 4 § 8.3): horizontal-then-vertical
/// with keywords or lengths, or vertical-then-horizontal only when both are
/// keywords.
fn parse_two_background_positions(
    first: BackgroundPositionToken,
    second: BackgroundPositionToken,
) -> Result<BackgroundPosition, ()> {
    let first_as_x = match first {
        BackgroundPositionToken::Value(value) => Some(positioned_axis(value)),
        other => horizontal_keyword(other),
    };
    let second_as_y = match second {
        BackgroundPositionToken::Value(value) => Some(positioned_axis(value)),
        other => vertical_keyword(other),
    };
    if let (Some(x), Some(y)) = (first_as_x, second_as_y) {
        return Ok(BackgroundPosition { x, y });
    }
    if let (Some(y), Some(x)) = (vertical_keyword(first), horizontal_keyword(second)) {
        return Ok(BackgroundPosition { x, y });
    }
    Err(())
}

fn edge_axis(edge: BackgroundPositionToken, offset: LengthPercentage) -> BackgroundPositionAxis {
    match edge {
        BackgroundPositionToken::Left | BackgroundPositionToken::Top => BackgroundPositionAxis::Start(offset),
        BackgroundPositionToken::Right | BackgroundPositionToken::Bottom => BackgroundPositionAxis::End(offset),
        _ => unreachable!(),
    }
}

/// Three-value `<bg-position>` (CSS Backgrounds 3 § 2.6): one axis is an edge
/// keyword plus offset and the other is an edge keyword or `center`, in either
/// axis order.
fn parse_three_background_positions(
    a: BackgroundPositionToken,
    b: BackgroundPositionToken,
    c: BackgroundPositionToken,
) -> Result<BackgroundPosition, ()> {
    use BackgroundPositionToken::*;
    match (a, b, c) {
        (h @ (Left | Right), Value(vx), v @ (Top | Bottom | Center)) => Ok(BackgroundPosition {
            x: edge_axis(h, vx),
            y: vertical_keyword(v).ok_or(())?,
        }),
        (h @ (Left | Right | Center), v @ (Top | Bottom), Value(vy)) => Ok(BackgroundPosition {
            x: horizontal_keyword(h).ok_or(())?,
            y: edge_axis(v, vy),
        }),
        (v @ (Top | Bottom), Value(vy), h @ (Left | Right | Center)) => Ok(BackgroundPosition {
            x: horizontal_keyword(h).ok_or(())?,
            y: edge_axis(v, vy),
        }),
        (v @ (Top | Bottom | Center), h @ (Left | Right), Value(vx)) => Ok(BackgroundPosition {
            x: edge_axis(h, vx),
            y: vertical_keyword(v).ok_or(())?,
        }),
        _ => Err(()),
    }
}

/// Four-value `<position>` (CSS Values 4 § 8.3): one horizontal edge plus
/// offset and one vertical edge plus offset, in either axis order.
fn parse_four_background_positions(
    a: BackgroundPositionToken,
    b: BackgroundPositionToken,
    c: BackgroundPositionToken,
    d: BackgroundPositionToken,
) -> Result<BackgroundPosition, ()> {
    use BackgroundPositionToken::*;
    match (a, b, c, d) {
        (h @ (Left | Right), Value(vx), v @ (Top | Bottom), Value(vy)) => Ok(BackgroundPosition {
            x: edge_axis(h, vx),
            y: edge_axis(v, vy),
        }),
        (v @ (Top | Bottom), Value(vy), h @ (Left | Right), Value(vx)) => Ok(BackgroundPosition {
            x: edge_axis(h, vx),
            y: edge_axis(v, vy),
        }),
        _ => Err(()),
    }
}

pub(crate) fn parse_background_repeat<'i>(input: &mut Parser<'i>) -> Result<BackgroundRepeat, ()> {
    let repeat = parse_background_repeat_inner(input)?;
    background_value_complete(input).then_some(repeat).ok_or(())
}

pub(crate) fn parse_background_repeat_list<'i>(input: &mut Parser<'i>) -> Result<Vec<BackgroundRepeat>, ()> {
    parse_comma_list(input, parse_background_repeat_inner)
}

pub(crate) fn parse_background_repeat_inner<'i>(input: &mut Parser<'i>) -> Result<BackgroundRepeat, ()> {
    if input.try_parse(|i| i.expect_ident_matching("repeat-x")).is_ok() {
        Ok(BackgroundRepeat {
            x: UIBackgroundRepeatStyle::Repeat,
            y: UIBackgroundRepeatStyle::NoRepeat,
        })
    } else if input.try_parse(|i| i.expect_ident_matching("repeat-y")).is_ok() {
        Ok(BackgroundRepeat {
            x: UIBackgroundRepeatStyle::NoRepeat,
            y: UIBackgroundRepeatStyle::Repeat,
        })
    } else {
        let x = parse_background_repeat_style(input)?;
        let y = input.try_parse(parse_background_repeat_style).unwrap_or(x);
        Ok(BackgroundRepeat { x, y })
    }
}

fn parse_background_repeat_style<'i>(input: &mut Parser<'i>) -> Result<UIBackgroundRepeatStyle, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "repeat" => Ok(UIBackgroundRepeatStyle::Repeat),
        "no-repeat" => Ok(UIBackgroundRepeatStyle::NoRepeat),
        "space" => Ok(UIBackgroundRepeatStyle::Space),
        "round" => Ok(UIBackgroundRepeatStyle::Round),
        _ => Err(()),
    }
}

/// Parses a non-empty comma-separated list of values for layered CSS properties.
pub(crate) fn parse_comma_list<'i, T>(
    input: &mut Parser<'i>,
    mut parse_item: impl FnMut(&mut Parser<'i>) -> Result<T, ()>,
) -> Result<Vec<T>, ()> {
    let mut items = Vec::new();
    loop {
        items.push(parse_item(input)?);
        if input.try_parse(|i| i.expect_comma()).is_err() {
            break;
        }
    }
    background_value_complete(input).then_some(items).ok_or(())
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

/// `<shadow> = <color>? && [<length>{2} <length [0,∞]>? <length>?] && inset?`
/// (CSS Backgrounds and Borders 3 § 6.1).
pub(crate) fn parse_single_box_shadow<'i>(input: &mut Parser<'i>) -> Result<BoxShadow, ()> {
    let mut inset = false;
    let mut color = None;
    let mut lengths = None;

    loop {
        if !inset && input.try_parse(|i| i.expect_ident_matching("inset")).is_ok() {
            inset = true;
            continue;
        }
        if lengths.is_none()
            && let Ok(parsed) = input.try_parse(parse_box_shadow_lengths)
        {
            lengths = Some(parsed);
            continue;
        }
        if color.is_none()
            && let Ok(parsed) = input.try_parse(parse_color_or_current)
        {
            color = Some(parsed);
            continue;
        }
        break;
    }

    let (offset_x, offset_y, blur_radius, spread_radius) = lengths.ok_or(())?;
    Ok(BoxShadow {
        offset_x,
        offset_y,
        blur_radius,
        spread_radius,
        color: color.unwrap_or(ColorOrCurrent::CurrentColor),
        inset,
    })
}

fn parse_box_shadow_lengths<'i>(input: &mut Parser<'i>) -> Result<(f32, f32, f32, f32), ()> {
    let offset_x = parse_px_value(input)?;
    let offset_y = parse_px_value(input)?;
    let (blur_radius, spread_radius) = if let Ok(blur) = input.try_parse(parse_nonnegative_px_value) {
        let spread = input.try_parse(parse_px_value).unwrap_or(0.0);
        (blur, spread)
    } else if input.try_parse(parse_px_value).is_ok() {
        // A third length was present and negative (invalid blur radius).
        return Err(());
    } else {
        (0.0, 0.0)
    };
    if input.try_parse(parse_px_value).is_ok() {
        return Err(());
    }
    Ok((offset_x, offset_y, blur_radius, spread_radius))
}

pub(crate) fn parse_px_value<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    if let Ok(px) = input.try_parse(|input| match crate::calc::parse(input)? {
        crate::calc::Value::Px(px) if px.is_finite() => Ok(px),
        _ => Err(()),
    }) {
        return Ok(px);
    }
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension { value, ref unit, .. } => crate::dimension::in_absolute_length_unit(value, unit)
            .filter(|px| px.is_finite())
            .ok_or(()),
        Token::Number { value: 0.0, .. } => Ok(0.0),
        _ => Err(()),
    }
}

/// Non-negative `<length [0,∞]>` in pixels: literal negative lengths are
/// invalid, while math functions (`calc()`) clamp to 0 per CSS Values 4 § 10.12.
pub(crate) fn parse_nonnegative_px_value<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    if let Ok(px) = input.try_parse(|input| match crate::calc::parse(input)? {
        crate::calc::Value::Px(px) if px.is_finite() => Ok(px.max(0.0)),
        _ => Err(()),
    }) {
        return Ok(px);
    }
    let px = parse_px_value(input)?;
    if px < 0.0 { Err(()) } else { Ok(px) }
}

pub(crate) fn parse_dashed_ident<'i>(input: &mut Parser<'i>) -> Result<String, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    if ident.starts_with("--") && ident.len() > 2 {
        Ok(ident.as_ref().to_owned())
    } else {
        Err(())
    }
}

/// `anchor-name`: `none | <dashed-ident>#`.
pub(crate) fn parse_anchor_name<'i>(input: &mut Parser<'i>) -> Result<AnchorName, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(AnchorName(Vec::new()));
    }
    let names = input
        .parse_comma_separated(|item| parse_dashed_ident(item).map_err(|()| ParseError::custom(())))
        .map_err(|_: ParseError<()>| ())?;
    if names.is_empty() {
        Err(())
    } else {
        Ok(AnchorName(names))
    }
}

/// `position-anchor`: `auto | none | <dashed-ident>`.
pub(crate) fn parse_position_anchor<'i>(input: &mut Parser<'i>) -> Result<PositionAnchor, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(PositionAnchor::Auto);
    }
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(PositionAnchor::None);
    }
    parse_dashed_ident(input).map(PositionAnchor::Name)
}

/// `nav-up`, `nav-right`, `nav-down`, `nav-left`: `auto | #id`.
pub(crate) fn parse_nav_target<'i>(input: &mut Parser<'i>) -> Result<NavTarget, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(NavTarget::Auto);
    }
    match input.next().map_err(|_| ())? {
        Token::IDHash(id) => Ok(NavTarget::Id(format!("#{id}"))),
        _ => Err(()),
    }
}

/// `position-area`: `none | <side> [center | span-left | span-right | span-top | span-bottom]?`.
pub(crate) fn parse_position_area<'i>(input: &mut Parser<'i>) -> Result<PositionArea, ()> {
    let first = input.expect_ident().map_err(|_| ())?;
    let side = match first.to_ascii_lowercase().as_str() {
        "none" => return Ok(PositionArea::None),
        "top" => PositionSide::Top,
        "bottom" => PositionSide::Bottom,
        "left" => PositionSide::Left,
        "right" => PositionSide::Right,
        _ => return Err(()),
    };
    let alignment = match input.try_parse(|i| i.expect_ident().map(|ident| ident.to_ascii_lowercase())) {
        Ok(second) => match (side, second.as_str()) {
            (PositionSide::Top | PositionSide::Bottom, "center") => PositionAlignment::Center,
            (PositionSide::Top | PositionSide::Bottom, "span-right") => PositionAlignment::Start,
            (PositionSide::Top | PositionSide::Bottom, "span-left") => PositionAlignment::End,
            (PositionSide::Left | PositionSide::Right, "center") => PositionAlignment::Center,
            (PositionSide::Left | PositionSide::Right, "span-bottom") => PositionAlignment::Start,
            (PositionSide::Left | PositionSide::Right, "span-top") => PositionAlignment::End,
            _ => return Err(()),
        },
        Err(_) => PositionAlignment::Center,
    };
    Ok(PositionArea::Area { side, alignment })
}

/// `position-try-fallbacks`: `none | [flip-block || flip-inline]`.
pub(crate) fn parse_position_try_fallbacks<'i>(input: &mut Parser<'i>) -> Result<PositionTryFallbacks, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(PositionTryFallbacks::NONE);
    }
    let mut fallbacks = PositionTryFallbacks::NONE;
    while !input.is_exhausted() {
        let ident = input.expect_ident().map_err(|_| ())?;
        match ident.to_ascii_lowercase().as_str() {
            "flip-block" if !fallbacks.flip_block => fallbacks.flip_block = true,
            "flip-inline" if !fallbacks.flip_inline => fallbacks.flip_inline = true,
            _ => return Err(()),
        }
    }
    if fallbacks.flip_block || fallbacks.flip_inline {
        Ok(fallbacks)
    } else {
        Err(())
    }
}

/// `interest-delay-start` / `interest-delay-end`: `normal | <time [0,∞]>`.
pub(crate) fn parse_interest_delay<'i>(input: &mut Parser<'i>) -> Result<InterestDelay, ()> {
    if input.try_parse(|i| i.expect_ident_matching("normal")).is_ok() {
        return Ok(InterestDelay::Normal);
    }
    let seconds = crate::dimension::time(input)?;
    (seconds.is_finite() && seconds >= 0.0)
        .then_some(InterestDelay::Seconds(seconds))
        .ok_or(())
}
