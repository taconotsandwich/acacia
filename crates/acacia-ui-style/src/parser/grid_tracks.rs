use super::*;
pub(crate) fn parse_track_list(input: &mut Parser<'_>) -> Result<Vec<TrackComponent>, ()> {
    let tracks = parse_track_list_prefix(input)?;
    if !input.is_exhausted() {
        return Err(());
    }
    Ok(tracks)
}

pub(crate) fn parse_track_list_prefix(input: &mut Parser<'_>) -> Result<Vec<TrackComponent>, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(Vec::new());
    }
    let mut tracks = Vec::new();
    let mut track_count = 0usize;
    while !input.is_exhausted() {
        let is_slash = {
            let state = input.state();
            let slash = input.try_parse(|i| i.expect_delim('/')).is_ok();
            input.reset(&state);
            slash
        };
        if is_slash {
            break;
        }
        if let Ok(names) = input.try_parse(read_line_names) {
            if !names.is_empty() {
                tracks.push(TrackComponent::LineNames(names));
            }
            continue;
        }
        if track_count >= MAX_GRID_TRACKS {
            return Err(());
        }
        let track = if input.try_parse(|i| i.expect_function_matching("repeat")).is_ok() {
            input
                .parse_nested_block(|inner| -> Result<_, ParseError<()>> {
                    read_repeat(inner).map_err(|_| ParseError::custom(()))
                })
                .map_err(|_| ())?
        } else {
            TrackComponent::Single(read_track(input)?)
        };
        track_count += 1;
        tracks.push(track);
    }
    if track_count == 0 || !valid_track_template(&tracks) {
        return Err(());
    }
    Ok(tracks)
}

pub(crate) fn read_line_names(input: &mut Parser<'_>) -> Result<Vec<String>, ()> {
    input.expect_square_bracket_block().map_err(|_| ())?;
    input
        .parse_nested_block(|inner| -> Result<Vec<String>, ParseError<()>> {
            let mut names = Vec::new();
            while !inner.is_exhausted() {
                let ident = inner.expect_ident()?.as_ref().to_owned();
                if matches!(
                    ident.to_ascii_lowercase().as_str(),
                    "inherit" | "initial" | "unset" | "revert" | "auto" | "span"
                ) {
                    return Err(ParseError::custom(()));
                }
                names.push(ident);
            }
            Ok(names)
        })
        .map_err(|_: ParseError<()>| ())
}

pub(crate) fn parse_auto_track_list_prefix(input: &mut Parser<'_>) -> Result<Vec<TrackSize>, ()> {
    let mut tracks = Vec::new();
    while !input.is_exhausted() {
        let state = input.state();
        if input.try_parse(|i| i.expect_delim('/')).is_ok() {
            input.reset(&state);
            break;
        }
        if tracks.len() >= MAX_GRID_TRACKS {
            return Err(());
        }
        tracks.push(read_track(input)?);
    }
    if tracks.is_empty() {
        return Err(());
    }
    Ok(tracks)
}

pub(crate) fn parse_auto_track_list(input: &mut Parser<'_>) -> Result<Vec<TrackSize>, ()> {
    let mut tracks = Vec::new();
    while !input.is_exhausted() {
        if tracks.len() >= MAX_GRID_TRACKS {
            return Err(());
        }
        tracks.push(read_track(input)?);
    }
    if tracks.is_empty() {
        return Err(());
    }
    Ok(tracks)
}

fn read_repeat(input: &mut Parser<'_>) -> Result<TrackComponent, ()> {
    let count = if let Ok(value) = input.try_parse(|i| i.expect_integer()) {
        TrackRepeat::Count(u16::try_from(value).ok().filter(|value| *value > 0).ok_or(())?)
    } else {
        let value = input.expect_ident().map_err(|_| ())?;
        if value.eq_ignore_ascii_case("auto-fill") {
            TrackRepeat::AutoFill
        } else if value.eq_ignore_ascii_case("auto-fit") {
            TrackRepeat::AutoFit
        } else {
            return Err(());
        }
    };
    input.expect_comma().map_err(|_| ())?;
    let tracks = parse_auto_track_list(input)?;
    Ok(TrackComponent::Repeat { count, tracks })
}

pub(crate) fn read_track(input: &mut Parser<'_>) -> Result<TrackSize, ()> {
    if let Ok(name) = input.try_parse(|i| i.expect_function().cloned()) {
        return input
            .parse_nested_block(|inner| -> Result<_, ParseError<()>> {
                let value = if name.eq_ignore_ascii_case("minmax") {
                    let min = read_breadth(inner).map_err(|_| ParseError::custom(()))?;
                    inner.expect_comma()?;
                    let max = read_breadth(inner).map_err(|_| ParseError::custom(()))?;
                    TrackSize::minmax(min, max).ok_or_else(|| ParseError::custom(()))?
                } else if name.eq_ignore_ascii_case("fit-content") {
                    let limit = nonnegative_length(inner).map_err(|_| ParseError::custom(()))?;
                    TrackSize::single(TrackBreadth::FitContent(limit))
                } else {
                    return Err(ParseError::custom(()));
                };
                inner.expect_exhausted()?;
                Ok(value)
            })
            .map_err(|_| ());
    }
    Ok(TrackSize::single(read_breadth(input)?))
}

fn read_breadth(input: &mut Parser<'_>) -> Result<TrackBreadth, ()> {
    if let Ok(value) = input.try_parse(|i| i.expect_ident().cloned()) {
        return if value.eq_ignore_ascii_case("auto") {
            Ok(TrackBreadth::Auto)
        } else if value.eq_ignore_ascii_case("min-content") {
            Ok(TrackBreadth::MinContent)
        } else if value.eq_ignore_ascii_case("max-content") {
            Ok(TrackBreadth::MaxContent)
        } else {
            Err(())
        };
    }
    if let Ok(value) = input.try_parse(|i| -> Result<_, ()> {
        match i.next().map_err(|_| ())? {
            Token::Dimension { value, unit, .. }
                if unit.eq_ignore_ascii_case("fr") && value.is_finite() && *value >= 0.0 =>
            {
                Ok(*value)
            }
            _ => Err(()),
        }
    }) {
        return Ok(TrackBreadth::Fr(value));
    }
    Ok(match nonnegative_length(input)? {
        LengthPercentage::Px(value) => TrackBreadth::Px(value),
        LengthPercentage::Percent(value) => TrackBreadth::Percent(value),
        LengthPercentage::Calc(_) => return Err(()),
    })
}

fn nonnegative_length(input: &mut Parser<'_>) -> Result<LengthPercentage, ()> {
    let result = parse_length_percentage(input)?;
    match result {
        LengthPercentage::Px(value) | LengthPercentage::Percent(value) if !value.is_finite() || value < 0.0 => Err(()),
        LengthPercentage::Px(_) | LengthPercentage::Percent(_) | LengthPercentage::Calc(_) => Ok(result),
    }
}
