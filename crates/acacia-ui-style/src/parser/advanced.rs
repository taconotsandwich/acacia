use super::*;

pub(super) fn parse_track_list<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<TrackSize>, ()> {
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

pub(super) fn parse_grid_line<'i, 't>(input: &mut Parser<'i, 't>) -> Result<GridLine, ()> {
    let start = parse_grid_line_value(input)?;
    let end = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        parse_grid_line_value(input)?
    } else {
        start + 1
    };
    Ok(GridLine { start, end })
}

pub(super) fn parse_grid_line_value<'i, 't>(input: &mut Parser<'i, 't>) -> Result<i16, ()> {
    let n = input.expect_number().map_err(|_| ())?;
    Ok(n as i16)
}

pub(super) fn parse_timing_function<'i, 't>(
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

pub(super) fn parse_transition<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<Transition>, ()> {
    let mut transitions = Vec::new();
    loop {
        let property = input.expect_ident().map_err(|_| ())?.as_ref().to_owned();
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

pub(super) fn parse_duration<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension {
            value, ref unit, ..
        } => {
            if unit.eq_ignore_ascii_case("s") {
                Ok(value)
            } else if unit.eq_ignore_ascii_case("ms") {
                Ok(value / 1000.0)
            } else {
                Err(())
            }
        }
        _ => Err(()),
    }
}

pub(super) fn parse_background_image<'i, 't>(input: &mut Parser<'i, 't>) -> Result<String, ()> {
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

pub(super) fn parse_box_shadow<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<BoxShadow>, ()> {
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

pub(super) fn parse_single_box_shadow<'i, 't>(input: &mut Parser<'i, 't>) -> Result<BoxShadow, ()> {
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

pub(super) fn parse_px_value<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension {
            value, ref unit, ..
        } if unit.eq_ignore_ascii_case("px") => Ok(value),
        Token::Number { value: 0.0, .. } => Ok(0.0),
        _ => Err(()),
    }
}
