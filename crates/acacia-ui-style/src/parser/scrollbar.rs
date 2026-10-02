//! The `scrollbar-transition` grammar.
//!
//! A bar is no element, so the `transition-*` longhands have no property to
//! name its parts by. This names them, and otherwise reads as one
//! `<single-transition>` per part does.

use cssparser::Parser;

use super::animation::{parse_duration, parse_timing_function};
use crate::property::{ScrollbarMotion, ScrollbarTransition, TimingFunction};

/// `none | <entry>#`, where an entry is
/// `<part> || <time [0s,inf]> || <easing-function> || <time>`: its components
/// in any order, the part required, the first time the duration and the
/// second the delay. A part named twice takes its last entry; a part named by
/// none jumps.
pub(crate) fn parse_scrollbar_transition<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<ScrollbarTransition, ()> {
    let mut transition = ScrollbarTransition::default();
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(transition);
    }
    loop {
        let (part, motion) = entry(input)?;
        *slot(&mut transition, part) = Some(motion);
        if input.try_parse(|i| i.expect_comma()).is_err() {
            return Ok(transition);
        }
    }
}

#[derive(Clone, Copy)]
enum Part {
    ThumbSize,
    ThumbLength,
    ButtonColor,
    ButtonWidth,
    ButtonHeight,
}

fn slot(transition: &mut ScrollbarTransition, part: Part) -> &mut Option<ScrollbarMotion> {
    match part {
        Part::ThumbSize => &mut transition.thumb_size,
        Part::ThumbLength => &mut transition.thumb_length,
        Part::ButtonColor => &mut transition.button_color,
        Part::ButtonWidth => &mut transition.button_width,
        Part::ButtonHeight => &mut transition.button_height,
    }
}

fn part<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Part, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "thumb-size" => Ok(Part::ThumbSize),
        "thumb-length" => Ok(Part::ThumbLength),
        "button-color" => Ok(Part::ButtonColor),
        "button-width" => Ok(Part::ButtonWidth),
        "button-height" => Ok(Part::ButtonHeight),
        _ => Err(()),
    }
}

fn entry<'i, 't>(input: &mut Parser<'i, 't>) -> Result<(Part, ScrollbarMotion), ()> {
    let mut named = None;
    let mut duration = None;
    let mut delay = None;
    let mut timing = None;
    loop {
        if duration.is_none() {
            if let Ok(seconds) = input.try_parse(parse_duration) {
                duration = Some(seconds);
                continue;
            }
        } else if delay.is_none() {
            if let Ok(seconds) = input.try_parse(crate::dimension::time) {
                delay = Some(seconds);
                continue;
            }
        }
        if timing.is_none() {
            if let Ok(function) = input.try_parse(parse_timing_function) {
                timing = Some(function);
                continue;
            }
        }
        if named.is_none() {
            if let Ok(parsed) = input.try_parse(part) {
                named = Some(parsed);
                continue;
            }
        }
        break;
    }
    let motion = ScrollbarMotion {
        duration: duration.unwrap_or(0.0),
        delay: delay.unwrap_or(0.0),
        timing: timing.unwrap_or(TimingFunction::Ease),
    };
    Ok((named.ok_or(())?, motion))
}
