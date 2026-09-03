use super::*;

/// `none | <track-size>+`. `none` is the initial value and leaves the box a
/// non-grid container, which is one empty track list.
pub(crate) fn parse_track_list<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<TrackSize>, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(Vec::new());
    }
    parse_auto_track_list(input)
}

/// `<track-size>+`, the grammar `grid-auto-columns` and `grid-auto-rows` take.
///
/// There is no `none` here and no empty list: a grid always sizes the tracks it
/// creates outside its template, and the initial `auto` is a one-entry list
/// rather than an absence. Keeping the list non-empty is what lets the layout
/// mapping hand the list straight over instead of inventing a fallback track.
pub(crate) fn parse_auto_track_list<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<TrackSize>, ()> {
    let mut tracks = Vec::new();
    loop {
        let result = input.try_parse(|i| {
            let token = i.next().map_err(|_| ())?;
            match *token {
                Token::Dimension {
                    value, ref unit, ..
                } => {
                    if unit.eq_ignore_ascii_case("px") {
                        Ok(TrackSize::Px(value))
                    } else if unit.eq_ignore_ascii_case("fr") {
                        Ok(TrackSize::Fr(value))
                    } else {
                        Err(())
                    }
                }
                Token::Percentage { unit_value, .. } => Ok(TrackSize::Percent(unit_value * 100.0)),
                Token::Ident(ref name) => match name.as_ref() {
                    "auto" => Ok(TrackSize::Auto),
                    "min-content" => Ok(TrackSize::MinContent),
                    "max-content" => Ok(TrackSize::MaxContent),
                    _ => Err(()),
                },
                _ => Err(()),
            }
        });
        match result {
            Ok(track) => tracks.push(track),
            Err(()) => break,
        }
    }
    if tracks.is_empty() {
        Err(())
    } else {
        Ok(tracks)
    }
}

/// `<grid-line> [ / <grid-line> ]?`, one grid item's area on one axis.
///
/// Omitting the second line leaves the end edge `auto`, which CSS reads as one
/// track from the start edge, and lets `grid-column: auto` say the whole axis
/// is up to automatic placement.
pub(crate) fn parse_grid_line<'i, 't>(input: &mut Parser<'i, 't>) -> Result<GridLine, ()> {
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
pub(crate) fn parse_grid_line_value<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Option<i16>, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(None);
    }
    let line = input.expect_integer().map_err(|_| ())?;
    i16::try_from(line)
        .ok()
        .filter(|line| *line != 0)
        .map(Some)
        .ok_or(())
}

/// `row | column | dense | row dense | column dense`.
///
/// `dense` alone is row-dense: CSS states the axis and the packing separately,
/// and an omitted axis is the initial `row`.
pub(crate) fn parse_grid_auto_flow<'i, 't>(input: &mut Parser<'i, 't>) -> Result<GridAutoFlow, ()> {
    let column = {
        let ident = input.expect_ident().map_err(|_| ())?;
        match ident.as_ref() {
            "row" => false,
            "column" => true,
            "dense" => return Ok(GridAutoFlow::RowDense),
            _ => return Err(()),
        }
    };
    let dense = input
        .try_parse(|i| i.expect_ident_matching("dense"))
        .is_ok();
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
pub(crate) fn parse_touch_action<'i, 't>(input: &mut Parser<'i, 't>) -> Result<TouchAction, ()> {
    let mut next = {
        let ident = input.expect_ident().map_err(|_| ())?;
        match ident.as_ref() {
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
            .try_parse(|input| input.expect_ident().map(|ident| ident.as_ref().to_owned()))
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

pub(crate) fn parse_timing_function<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<TimingFunction, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "ease" => Ok(TimingFunction::Ease),
        "linear" => Ok(TimingFunction::Linear),
        "ease-in" => Ok(TimingFunction::EaseIn),
        "ease-out" => Ok(TimingFunction::EaseOut),
        "ease-in-out" => Ok(TimingFunction::EaseInOut),
        _ => Err(()),
    }
}

/// One authored transition target: `all`, a longhand name, or a shorthand name
/// standing for every longhand it writes.
///
/// A name this runtime does not implement is rejected here rather than stored
/// and silently never animated.
fn parse_transition_property<'i, 't>(input: &mut Parser<'i, 't>) -> Result<TransitionProperty, ()> {
    let name = input.expect_ident().map_err(|_| ())?.as_ref().to_owned();
    if name.eq_ignore_ascii_case("all") {
        return Ok(TransitionProperty::All);
    }
    if let Some(id) = crate::property::registry::longhand_id(&name) {
        return Ok(TransitionProperty::Longhands(vec![id]));
    }
    let longhands = crate::property::registry::shorthand_longhands(&name);
    if longhands.is_empty() {
        return Err(());
    }
    Ok(TransitionProperty::Longhands(longhands))
}

/// `none | [ <property> <duration> <easing>? ]#`. `none` is the initial value
/// and declares no transitions at all.
pub(crate) fn parse_transition<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<Transition>, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(Vec::new());
    }
    let mut transitions = Vec::new();
    loop {
        let property = parse_transition_property(input)?;
        let duration_secs = parse_duration(input)?;
        let timing_function = input
            .try_parse(parse_timing_function)
            .unwrap_or(TimingFunction::Ease);
        transitions.push(Transition {
            property,
            duration_secs,
            timing_function,
        });
        if input.try_parse(|i| i.expect_comma()).is_err() {
            break;
        }
    }
    if transitions.is_empty() {
        Err(())
    } else {
        Ok(transitions)
    }
}

/// `<time [0s,inf]>`: how long a transition takes, in seconds.
///
/// A negative duration is no duration at all, and refusing it here drops the
/// whole `transition` value: one unreadable entry in a comma-separated list
/// leaves the declaration saying nothing, which is what CSS asks for and what
/// keeps a half-read list from reaching the transition runtime.
pub(crate) fn parse_duration<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    let seconds = crate::dimension::time(input)?;
    (seconds >= 0.0).then_some(seconds).ok_or(())
}

pub(crate) fn parse_background_image<'i, 't>(input: &mut Parser<'i, 't>) -> Result<String, ()> {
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
        .map_err(|_: ParseError<'i, ()>| ())
}

pub(crate) fn parse_background_size<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<BackgroundSize, ()> {
    let size = if input
        .try_parse(|i| i.expect_ident_matching("cover"))
        .is_ok()
    {
        BackgroundSize::Cover
    } else if input
        .try_parse(|i| i.expect_ident_matching("contain"))
        .is_ok()
    {
        BackgroundSize::Contain
    } else {
        let width = parse_background_size_value(input)?;
        let height = input
            .try_parse(parse_background_size_value)
            .unwrap_or(BackgroundSizeValue::Auto);
        BackgroundSize::Explicit { width, height }
    };
    background_value_complete(input).then_some(size).ok_or(())
}

fn parse_background_size_value<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<BackgroundSizeValue, ()> {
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

pub(crate) fn parse_background_position<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<BackgroundPosition, ()> {
    let mut tokens = Vec::with_capacity(4);
    while tokens.len() < 5 {
        let Ok(token) = input.try_parse(parse_background_position_token) else {
            break;
        };
        tokens.push(token);
    }
    if !background_value_complete(input) {
        return Err(());
    }
    match tokens.as_slice() {
        [] => Err(()),
        [token] => parse_one_background_position(*token),
        [first, second] => parse_two_background_positions(*first, *second),
        [..] if tokens.len() <= 4 => parse_edge_offset_background_position(&tokens),
        _ => Err(()),
    }
}

fn parse_background_position_token<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<BackgroundPositionToken, ()> {
    if let Ok(ident) = input.try_parse(|i| i.expect_ident().map(|value| value.as_ref().to_owned()))
    {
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
        BackgroundPositionToken::Left => Some(BackgroundPositionAxis::Offset(
            LengthPercentage::Percent(0.0),
        )),
        BackgroundPositionToken::Right => Some(BackgroundPositionAxis::Offset(
            LengthPercentage::Percent(100.0),
        )),
        BackgroundPositionToken::Center => Some(centered_axis()),
        _ => None,
    }
}

fn vertical_keyword(token: BackgroundPositionToken) -> Option<BackgroundPositionAxis> {
    match token {
        BackgroundPositionToken::Top => Some(BackgroundPositionAxis::Offset(
            LengthPercentage::Percent(0.0),
        )),
        BackgroundPositionToken::Bottom => Some(BackgroundPositionAxis::Offset(
            LengthPercentage::Percent(100.0),
        )),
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
    Ok(BackgroundPosition {
        x,
        y: centered_axis(),
    })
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

fn parse_edge_offset_background_position(
    tokens: &[BackgroundPositionToken],
) -> Result<BackgroundPosition, ()> {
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
                BackgroundPositionToken::Left | BackgroundPositionToken::Top => {
                    BackgroundPositionAxis::Start(offset)
                }
                BackgroundPositionToken::Right | BackgroundPositionToken::Bottom => {
                    BackgroundPositionAxis::End(offset)
                }
                _ => unreachable!(),
            };
            let slot = if token.is_horizontal_edge() {
                &mut x
            } else {
                &mut y
            };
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

pub(crate) fn parse_background_repeat<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<BackgroundRepeat, ()> {
    let repeat = if input
        .try_parse(|i| i.expect_ident_matching("repeat-x"))
        .is_ok()
    {
        BackgroundRepeat {
            x: BackgroundRepeatStyle::Repeat,
            y: BackgroundRepeatStyle::NoRepeat,
        }
    } else if input
        .try_parse(|i| i.expect_ident_matching("repeat-y"))
        .is_ok()
    {
        BackgroundRepeat {
            x: BackgroundRepeatStyle::NoRepeat,
            y: BackgroundRepeatStyle::Repeat,
        }
    } else {
        let x = parse_background_repeat_style(input)?;
        let y = input.try_parse(parse_background_repeat_style).unwrap_or(x);
        BackgroundRepeat { x, y }
    };
    background_value_complete(input).then_some(repeat).ok_or(())
}

fn parse_background_repeat_style<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<BackgroundRepeatStyle, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "repeat" => Ok(BackgroundRepeatStyle::Repeat),
        "no-repeat" => Ok(BackgroundRepeatStyle::NoRepeat),
        "space" => Ok(BackgroundRepeatStyle::Space),
        "round" => Ok(BackgroundRepeatStyle::Round),
        _ => Err(()),
    }
}

fn background_value_complete<'i, 't>(input: &mut Parser<'i, 't>) -> bool {
    if input.is_exhausted() {
        return true;
    }
    let state = input.state();
    let only_important =
        input.try_parse(cssparser::parse_important).is_ok() && input.is_exhausted();
    input.reset(&state);
    only_important
}

pub(crate) fn parse_box_shadow<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<BoxShadow>, ()> {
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

pub(crate) fn parse_single_box_shadow<'i, 't>(input: &mut Parser<'i, 't>) -> Result<BoxShadow, ()> {
    let inset = input
        .try_parse(|i| i.expect_ident_matching("inset"))
        .is_ok();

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

pub(crate) fn parse_px_value<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension {
            value, ref unit, ..
        } if unit.eq_ignore_ascii_case("px") => Ok(value),
        Token::Number { value: 0.0, .. } => Ok(0.0),
        _ => Err(()),
    }
}
