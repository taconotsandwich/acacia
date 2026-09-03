//! The grammars the transition longhands take.
//!
//! Each of the four is a comma-separated list, and each list is parsed whole or
//! not at all: one unreadable entry leaves the declaration saying nothing,
//! which is what CSS asks for and what keeps a half-read list from reaching the
//! transition runtime.

use cssparser::{ParseError, Parser};

use crate::property::{CubicBezier, StepPosition, Steps, TimingFunction};
use crate::transition::TransitionTarget;

/// `<easing-function>`: one of the five named curves, an explicit
/// `cubic-bezier()`, or a `steps()` staircase.
pub(crate) fn parse_timing_function<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<TimingFunction, ()> {
    if let Ok(curve) = input.try_parse(parse_cubic_bezier) {
        return Ok(TimingFunction::CubicBezier(curve));
    }
    if let Ok(steps) = input.try_parse(parse_steps) {
        return Ok(TimingFunction::Steps(steps));
    }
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

/// `cubic-bezier(<x1>, <y1>, <x2>, <y2>)`.
fn parse_cubic_bezier<'i, 't>(input: &mut Parser<'i, 't>) -> Result<CubicBezier, ()> {
    input
        .expect_function_matching("cubic-bezier")
        .map_err(|_| ())?;
    input
        .parse_nested_block(|inner| -> Result<_, ParseError<'_, ()>> {
            Ok(read_cubic_bezier(inner))
        })
        .unwrap_or(Err(()))
}

/// The four control-point coordinates of a `cubic-bezier()`.
///
/// The x coordinates are the ones time runs along, so a curve whose control
/// points leave [0, 1] is not a function of time and is refused.
fn read_cubic_bezier(input: &mut Parser<'_, '_>) -> Result<CubicBezier, ()> {
    let x1 = input.expect_number().map_err(|_| ())?;
    input.expect_comma().map_err(|_| ())?;
    let y1 = input.expect_number().map_err(|_| ())?;
    input.expect_comma().map_err(|_| ())?;
    let x2 = input.expect_number().map_err(|_| ())?;
    input.expect_comma().map_err(|_| ())?;
    let y2 = input.expect_number().map_err(|_| ())?;
    if !(0.0..=1.0).contains(&x1) || !(0.0..=1.0).contains(&x2) {
        return Err(());
    }
    Ok(CubicBezier { x1, y1, x2, y2 })
}

/// `steps(<count>, <position>?)`. `end` is the position CSS leaves out.
fn parse_steps<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Steps, ()> {
    input.expect_function_matching("steps").map_err(|_| ())?;
    input
        .parse_nested_block(|inner| -> Result<_, ParseError<'_, ()>> { Ok(read_steps(inner)) })
        .unwrap_or(Err(()))
}

/// How many steps a staircase has, and where each one jumps.
fn read_steps(input: &mut Parser<'_, '_>) -> Result<Steps, ()> {
    let count = input.expect_integer().map_err(|_| ())?;
    let position = match input.try_parse(|input| input.expect_comma()) {
        Ok(()) => parse_step_position(input)?,
        Err(_) => StepPosition::JumpEnd,
    };
    // A staircase needs a step to climb, and one that jumps at neither end
    // needs two: with a single step it would never leave the value it started
    // on.
    let least = match position {
        StepPosition::JumpNone => 2,
        _ => 1,
    };
    if count < least {
        return Err(());
    }
    Ok(Steps {
        count: count as u32,
        position,
    })
}

fn parse_step_position<'i, 't>(input: &mut Parser<'i, 't>) -> Result<StepPosition, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "jump-start" | "start" => Ok(StepPosition::JumpStart),
        "jump-end" | "end" => Ok(StepPosition::JumpEnd),
        "jump-none" => Ok(StepPosition::JumpNone),
        "jump-both" => Ok(StepPosition::JumpBoth),
        _ => Err(()),
    }
}

/// One authored transition target: `all`, a longhand name, or a shorthand name
/// standing for every longhand it writes.
///
/// A name this runtime does not implement is rejected here rather than stored
/// and silently never animated.
fn parse_transition_target<'i, 't>(input: &mut Parser<'i, 't>) -> Result<TransitionTarget, ()> {
    let name = input.expect_ident().map_err(|_| ())?.as_ref().to_owned();
    if name.eq_ignore_ascii_case("all") {
        return Ok(TransitionTarget::All);
    }
    if let Some(id) = crate::property::registry::longhand_id(&name) {
        return Ok(TransitionTarget::Longhands(vec![id]));
    }
    let longhands = crate::property::registry::shorthand_longhands(&name);
    if longhands.is_empty() {
        return Err(());
    }
    Ok(TransitionTarget::Longhands(longhands))
}

/// `none | <single-transition-property>#`.
///
/// `none` is the empty list: an element that transitions nothing still has the
/// three other lists, which say how long a movement it never starts would take.
pub(crate) fn parse_transition_property<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<TransitionTarget>, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(Vec::new());
    }
    comma_list(input, parse_transition_target)
}

/// `<time [0s,inf]>#`: how long each movement takes.
///
/// A negative duration is no duration at all, so it is refused rather than
/// clamped to something the author did not write.
pub(crate) fn parse_transition_duration<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<f32>, ()> {
    comma_list(input, parse_duration)
}

/// `<time>#`: how long each movement waits first. A negative delay is legal and
/// starts the movement already part way through.
pub(crate) fn parse_transition_delay<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<f32>, ()> {
    comma_list(input, crate::dimension::time)
}

/// `<easing-function>#`: how each movement is paced.
pub(crate) fn parse_transition_timing_function<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<TimingFunction>, ()> {
    comma_list(input, parse_timing_function)
}

/// `<time [0s,inf]>`: a span of time that can hold a movement.
pub(crate) fn parse_duration<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    let seconds = crate::dimension::time(input)?;
    (seconds >= 0.0).then_some(seconds).ok_or(())
}

/// The four lists one `transition` shorthand declares.
pub(crate) struct TransitionShorthand {
    pub(crate) targets: Vec<TransitionTarget>,
    pub(crate) durations: Vec<f32>,
    pub(crate) delays: Vec<f32>,
    pub(crate) timings: Vec<TimingFunction>,
}

/// `none | <single-transition>#`, where a single transition is
/// `[ none | <property> ] || <easing-function> || <time> || <time>`: the
/// components may be written in any order, and the first time is the duration.
///
/// The shorthand resets all four longhands, so every component it leaves out
/// is written as its own initial value rather than left as it was.
pub(crate) fn parse_transition_shorthand<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<TransitionShorthand, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(TransitionShorthand {
            targets: Vec::new(),
            durations: vec![0.0],
            delays: vec![0.0],
            timings: vec![TimingFunction::Ease],
        });
    }
    let items = comma_list(input, parse_single_transition)?;
    let mut shorthand = TransitionShorthand {
        targets: Vec::with_capacity(items.len()),
        durations: Vec::with_capacity(items.len()),
        delays: Vec::with_capacity(items.len()),
        timings: Vec::with_capacity(items.len()),
    };
    for (target, duration, delay, timing) in items {
        shorthand.targets.push(target);
        shorthand.durations.push(duration);
        shorthand.delays.push(delay);
        shorthand.timings.push(timing);
    }
    Ok(shorthand)
}

/// One `<single-transition>`: its four components in any order, each written at
/// most once, with the ones left out at their initial values.
fn parse_single_transition<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<(TransitionTarget, f32, f32, TimingFunction), ()> {
    let mut target = None;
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
        if target.is_none() {
            if let Ok(parsed) = input.try_parse(parse_transition_target) {
                target = Some(parsed);
                continue;
            }
        }
        break;
    }
    if target.is_none() && duration.is_none() && delay.is_none() && timing.is_none() {
        return Err(());
    }
    Ok((
        target.unwrap_or(TransitionTarget::All),
        duration.unwrap_or(0.0),
        delay.unwrap_or(0.0),
        timing.unwrap_or(TimingFunction::Ease),
    ))
}

/// `<value>#`: one or more values separated by commas, all of them read or
/// none of them.
fn comma_list<'i, 't, T>(
    input: &mut Parser<'i, 't>,
    mut value: impl FnMut(&mut Parser<'i, 't>) -> Result<T, ()>,
) -> Result<Vec<T>, ()> {
    let mut values = vec![value(input)?];
    while input.try_parse(|i| i.expect_comma()).is_ok() {
        values.push(value(input)?);
    }
    Ok(values)
}
