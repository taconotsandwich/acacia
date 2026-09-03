//! The grammars the transition and animation longhands take.
//!
//! Every one of them is a comma-separated list, and each list is parsed whole
//! or not at all: one unreadable entry leaves the declaration saying nothing,
//! which is what CSS asks for and what keeps a half-read list from reaching the
//! runtime. The two families share this module because they share their
//! grammar: a duration is a duration and an easing function is an easing
//! function whichever longhand asked for it.

use cssparser::{ParseError, Parser};

use crate::property::{
    CubicBezier, FillMode, IterationCount, PlayState, PlaybackDirection, StepPosition, Steps,
    TimingFunction,
};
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

// ---------------------------------------------------------------------------
// Animations
// ---------------------------------------------------------------------------

/// `[ none | <keyframes-name> ]#`: which `@keyframes` rule each animation runs.
///
/// `none` is kept as an entry rather than dropped, because the eight lists pair
/// up by index: `animation-name: none, fade` declares two animations and the
/// second one is the only one that moves anything.
pub(crate) fn parse_animation_name<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<Option<String>>, ()> {
    comma_list(input, parse_single_animation_name)
}

/// `none | <keyframes-name>`, where a name is a custom identifier or a string.
///
/// The CSS-wide keywords are what a declaration says instead of a value, so
/// they are not names a `@keyframes` rule can be found by.
fn parse_single_animation_name<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Option<String>, ()> {
    if let Ok(quoted) =
        input.try_parse(|input| input.expect_string().map(|s| s.as_ref().to_owned()))
    {
        return Ok(Some(quoted));
    }
    let ident = input.expect_ident().map_err(|_| ())?.as_ref().to_owned();
    if ident.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    match is_css_wide_keyword(&ident) {
        true => Err(()),
        false => Ok(Some(ident)),
    }
}

/// Whether `ident` is a keyword CSS reserves on every property.
fn is_css_wide_keyword(ident: &str) -> bool {
    ["initial", "inherit", "unset", "revert", "revert-layer"]
        .iter()
        .any(|keyword| ident.eq_ignore_ascii_case(keyword))
}

/// `<time [0s,inf]>#`: how long one run of each animation takes.
pub(crate) fn parse_animation_duration<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<f32>, ()> {
    comma_list(input, parse_duration)
}

/// `<time>#`: how long each animation waits first. A negative delay starts it
/// already part way through its first run.
pub(crate) fn parse_animation_delay<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<f32>, ()> {
    comma_list(input, crate::dimension::time)
}

/// `<single-animation-iteration-count>#`: how many runs each animation has.
pub(crate) fn parse_animation_iteration_count<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<IterationCount>, ()> {
    comma_list(input, parse_iteration_count)
}

/// `infinite | <number [0,inf]>`.
///
/// A negative count is not a number of runs, so it is refused rather than
/// clamped to one the author did not write.
fn parse_iteration_count<'i, 't>(input: &mut Parser<'i, 't>) -> Result<IterationCount, ()> {
    if input
        .try_parse(|i| i.expect_ident_matching("infinite"))
        .is_ok()
    {
        return Ok(IterationCount::Infinite);
    }
    let count = input.expect_number().map_err(|_| ())?;
    (count >= 0.0)
        .then_some(IterationCount::Finite(count))
        .ok_or(())
}

/// `<single-animation-direction>#`: which way round each run plays.
pub(crate) fn parse_animation_direction<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<PlaybackDirection>, ()> {
    comma_list(input, parse_playback_direction)
}

fn parse_playback_direction<'i, 't>(input: &mut Parser<'i, 't>) -> Result<PlaybackDirection, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "normal" => Ok(PlaybackDirection::Normal),
        "reverse" => Ok(PlaybackDirection::Reverse),
        "alternate" => Ok(PlaybackDirection::Alternate),
        "alternate-reverse" => Ok(PlaybackDirection::AlternateReverse),
        _ => Err(()),
    }
}

/// `<single-animation-fill-mode>#`: what each animation writes outside its runs.
pub(crate) fn parse_animation_fill_mode<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<FillMode>, ()> {
    comma_list(input, parse_fill_mode)
}

fn parse_fill_mode<'i, 't>(input: &mut Parser<'i, 't>) -> Result<FillMode, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(FillMode::None);
    }
    parse_named_fill_mode(input)
}

/// The fill modes that are only a fill mode.
///
/// `none` is left out because it is also an animation name, and the `animation`
/// shorthand has to read the two apart; every other spelling means one thing.
fn parse_named_fill_mode<'i, 't>(input: &mut Parser<'i, 't>) -> Result<FillMode, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "forwards" => Ok(FillMode::Forwards),
        "backwards" => Ok(FillMode::Backwards),
        "both" => Ok(FillMode::Both),
        _ => Err(()),
    }
}

/// `<single-animation-play-state>#`: whether each animation's clock is moving.
pub(crate) fn parse_animation_play_state<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<PlayState>, ()> {
    comma_list(input, parse_play_state)
}

fn parse_play_state<'i, 't>(input: &mut Parser<'i, 't>) -> Result<PlayState, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "running" => Ok(PlayState::Running),
        "paused" => Ok(PlayState::Paused),
        _ => Err(()),
    }
}

/// `<easing-function>#`: the pacing each animation gives a key that states none
/// of its own.
pub(crate) fn parse_animation_timing_function<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<TimingFunction>, ()> {
    comma_list(input, parse_timing_function)
}

/// The eight lists one `animation` shorthand declares.
pub(crate) struct AnimationShorthand {
    pub(crate) names: Vec<Option<String>>,
    pub(crate) durations: Vec<f32>,
    pub(crate) delays: Vec<f32>,
    pub(crate) iteration_counts: Vec<IterationCount>,
    pub(crate) directions: Vec<PlaybackDirection>,
    pub(crate) fill_modes: Vec<FillMode>,
    pub(crate) play_states: Vec<PlayState>,
    pub(crate) timings: Vec<TimingFunction>,
}

/// `<single-animation>#`, where a single animation is every component in any
/// order, each written at most once.
///
/// The shorthand resets all eight longhands, so a component it leaves out is
/// written as its own initial value rather than left as it was.
pub(crate) fn parse_animation_shorthand<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<AnimationShorthand, ()> {
    let items = comma_list(input, parse_single_animation)?;
    let mut shorthand = AnimationShorthand {
        names: Vec::with_capacity(items.len()),
        durations: Vec::with_capacity(items.len()),
        delays: Vec::with_capacity(items.len()),
        iteration_counts: Vec::with_capacity(items.len()),
        directions: Vec::with_capacity(items.len()),
        fill_modes: Vec::with_capacity(items.len()),
        play_states: Vec::with_capacity(items.len()),
        timings: Vec::with_capacity(items.len()),
    };
    for single in items {
        shorthand.names.push(single.name);
        shorthand.durations.push(single.duration_secs);
        shorthand.delays.push(single.delay_secs);
        shorthand.iteration_counts.push(single.iteration_count);
        shorthand.directions.push(single.direction);
        shorthand.fill_modes.push(single.fill);
        shorthand.play_states.push(single.play_state);
        shorthand.timings.push(single.timing);
    }
    Ok(shorthand)
}

/// What one `<single-animation>` said, with everything it left out at the
/// value CSS starts that longhand at.
struct SingleAnimation {
    name: Option<String>,
    duration_secs: f32,
    delay_secs: f32,
    iteration_count: IterationCount,
    direction: PlaybackDirection,
    fill: FillMode,
    play_state: PlayState,
    timing: TimingFunction,
}

/// One `<single-animation>`: its components in any order, each written at most
/// once, with the first time the duration and the second the delay.
///
/// The name is read last, because a bare identifier that spells one of the
/// keyword components is that component: `animation: 1s reverse` reverses the
/// runs of an animation with no name rather than running `@keyframes reverse`.
fn parse_single_animation<'i, 't>(input: &mut Parser<'i, 't>) -> Result<SingleAnimation, ()> {
    let mut duration = None;
    let mut delay = None;
    let mut timing = None;
    let mut iteration_count = None;
    let mut direction = None;
    let mut fill = None;
    let mut play_state = None;
    let mut name = None;
    let mut wrote_name = false;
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
        if iteration_count.is_none() {
            if let Ok(count) = input.try_parse(parse_iteration_count) {
                iteration_count = Some(count);
                continue;
            }
        }
        if direction.is_none() {
            if let Ok(parsed) = input.try_parse(parse_playback_direction) {
                direction = Some(parsed);
                continue;
            }
        }
        if fill.is_none() {
            if let Ok(parsed) = input.try_parse(parse_named_fill_mode) {
                fill = Some(parsed);
                continue;
            }
        }
        if play_state.is_none() {
            if let Ok(parsed) = input.try_parse(parse_play_state) {
                play_state = Some(parsed);
                continue;
            }
        }
        // Every keyword component has been offered the token, so an identifier
        // that reaches here is a name. `none` is the one spelling that is both,
        // and it names the animation first: an animation with no name is what
        // `animation: none` is for, and `none` is the fill mode's initial value
        // anyway, so nothing is lost by reading it that way round.
        if !wrote_name {
            if let Ok(parsed) = input.try_parse(parse_single_animation_name) {
                name = parsed;
                wrote_name = true;
                continue;
            }
        }
        if fill.is_none() {
            if let Ok(parsed) = input.try_parse(parse_fill_mode) {
                fill = Some(parsed);
                continue;
            }
        }
        break;
    }
    if !wrote_name
        && duration.is_none()
        && delay.is_none()
        && timing.is_none()
        && iteration_count.is_none()
        && direction.is_none()
        && fill.is_none()
        && play_state.is_none()
    {
        return Err(());
    }
    Ok(SingleAnimation {
        name,
        duration_secs: duration.unwrap_or(0.0),
        delay_secs: delay.unwrap_or(0.0),
        iteration_count: iteration_count.unwrap_or(IterationCount::Finite(1.0)),
        direction: direction.unwrap_or(PlaybackDirection::Normal),
        fill: fill.unwrap_or(FillMode::None),
        play_state: play_state.unwrap_or(PlayState::Running),
        timing: timing.unwrap_or(TimingFunction::Ease),
    })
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
