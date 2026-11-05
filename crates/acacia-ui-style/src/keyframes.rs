//! What an authored `@keyframes` rule says, and how an element turns one into
//! a timeline.
//!
//! A `@keyframes` rule is a name and a set of blocks, each written at one or
//! more offsets through a run and holding ordinary declarations. It says
//! nothing about how long a run takes or how many there are: that is the
//! element's own `animation-*` longhands, which CSS states as eight lists read
//! at the same index the way the transition longhands are four. Pairing those
//! lists up is [`animations`], and turning one of them plus a rule into the
//! compiled [`Timeline`] the runtime samples is [`compile`].
//!
//! The values a block declares are read the way every other declared value is
//! read - through the cascade's own machinery, against the element's computed
//! style - so a keyframe cannot say anything a declaration could not, and there
//! is no second value model to keep in step with the first.

use std::collections::BTreeMap;

use acacia_ui_api::UiPropertyId;

use crate::animation::AnimatableValue;
use crate::animation::timeline::{Keyframe, Timeline, Track};
use crate::computed::ComputedStyle;
use crate::property::registry::{self, UiPropertyDescriptor};
use crate::property::{FillMode, IterationCount, PlayState, PlaybackDirection, TimingFunction};
use crate::specified::Declaration;
use crate::units;

/// One `@keyframes` rule: the name elements find it by, and the blocks written
/// under it in authored order.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyframesRule {
    /// The name `animation-name` matches against.
    pub name: String,
    /// The blocks the rule holds, in the order they were written.
    pub blocks: Vec<KeyframeBlock>,
}

/// One block inside a `@keyframes` rule.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyframeBlock {
    /// Where in a run the block was written, from 0 for `from` to 1 for `to`.
    /// One block may be written at several offsets: `0%, 100% { … }` says the
    /// same thing at both ends.
    pub offsets: Vec<f32>,
    /// The declarations the block holds, in authored order.
    pub declarations: Vec<Declaration>,
}

/// One declared animation: the eight `animation-*` lists read at one index.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Animation<'a> {
    /// The `@keyframes` rule this entry runs, or `None` where the author wrote
    /// `none` and the entry exists only to hold the other lists in step.
    pub name: Option<&'a str>,
    /// How long one run takes.
    pub duration_secs: f32,
    /// How long the animation waits before its first run.
    pub delay_secs: f32,
    /// How many runs there are.
    pub iteration_count: IterationCount,
    /// Which way round each run plays.
    pub direction: PlaybackDirection,
    /// What the animation writes outside its runs.
    pub fill: FillMode,
    /// Whether the animation's clock is moving.
    pub play_state: PlayState,
    /// The pacing a key that states none of its own takes.
    pub timing_function: TimingFunction,
}

/// The value a list falls back to when it is empty, which the initial values
/// keep it from being.
const INITIAL_DURATION_SECS: f32 = 0.0;
const INITIAL_DELAY_SECS: f32 = 0.0;
const INITIAL_ITERATION_COUNT: IterationCount = IterationCount::Finite(1.0);
const INITIAL_DIRECTION: PlaybackDirection = PlaybackDirection::Normal;
const INITIAL_FILL: FillMode = FillMode::None;
const INITIAL_PLAY_STATE: PlayState = PlayState::Running;
const INITIAL_TIMING_FUNCTION: TimingFunction = TimingFunction::Ease;

/// The animations `style` declares: one per entry of `animation-name`, with the
/// other seven lists cycled to its length.
///
/// `animation-name` is the list that says how many animations there are, so an
/// element that declares durations and nothing else declares no animation.
pub fn animations(style: &ComputedStyle) -> impl Iterator<Item = Animation<'_>> {
    style
        .animation_name
        .iter()
        .enumerate()
        .map(|(index, name)| Animation {
            name: name.as_deref(),
            duration_secs: cycled(&style.animation_duration, index, INITIAL_DURATION_SECS),
            delay_secs: cycled(&style.animation_delay, index, INITIAL_DELAY_SECS),
            iteration_count: cycled(
                &style.animation_iteration_count,
                index,
                INITIAL_ITERATION_COUNT,
            ),
            direction: cycled(&style.animation_direction, index, INITIAL_DIRECTION),
            fill: cycled(&style.animation_fill_mode, index, INITIAL_FILL),
            play_state: cycled(&style.animation_play_state, index, INITIAL_PLAY_STATE),
            timing_function: cycled(
                &style.animation_timing_function,
                index,
                INITIAL_TIMING_FUNCTION,
            ),
        })
}

/// The entry of `list` at `index`, cycling once the list runs out.
fn cycled<T: Copy>(list: &[T], index: usize, initial: T) -> T {
    match list.is_empty() {
        true => initial,
        false => list[index % list.len()],
    }
}

/// The timeline `rule` describes for an element whose cascaded style is `base`,
/// with the timing `animation` gives it.
///
/// `context` is what a declared value may need to be read at all: the font
/// sizes lengths are relative to and the box `vw` and safe areas are measured
/// against. It is the element's own, so a keyframe is worth exactly what the
/// same declaration would have been worth had it been written on the element.
pub fn compile(
    rule: &KeyframesRule,
    animation: &Animation<'_>,
    base: &ComputedStyle,
    context: &units::Context,
) -> Timeline {
    let mut tracks: BTreeMap<u32, Vec<Keyframe>> = BTreeMap::new();
    for block in &rule.blocks {
        let (style, timing) = block_style(block, base, context);
        for descriptor in declared_longhands(block) {
            let Some(value) = descriptor.animatable_value(&style) else {
                // A longhand a keyframe may not move says nothing here rather
                // than jumping at some point through the run: CSS animates what
                // interpolates and leaves the rest to the cascade.
                continue;
            };
            for &offset in &block.offsets {
                tracks
                    .entry(descriptor.id().get())
                    .or_default()
                    .push(Keyframe {
                        offset,
                        value,
                        timing,
                    });
            }
        }
    }

    let tracks: Vec<Track> = tracks
        .into_iter()
        .filter_map(|(id, keys)| {
            let property = UiPropertyId::new(id);
            Track::new(property, filled(keys, property, base))
        })
        .collect();

    let mut timeline = Timeline::new(tracks, animation.duration_secs);
    timeline.delay_secs = animation.delay_secs;
    timeline.iteration_count = animation.iteration_count;
    timeline.direction = animation.direction;
    timeline.fill = animation.fill;
    timeline.timing = animation.timing_function;
    timeline
}

/// The style one block describes, and the pacing it gives the movement that
/// leaves it.
///
/// The block's declarations are applied over the element's own computed style,
/// so a keyframe that says `width: 50%` is worth what that declaration would
/// have been worth on the element, and a longhand the block leaves out keeps
/// the value the cascade gave it.
fn block_style(
    block: &KeyframeBlock,
    base: &ComputedStyle,
    context: &units::Context,
) -> (ComputedStyle, Option<TimingFunction>) {
    let mut style = base.clone();
    let mut declares_timing = false;
    for declaration in &block.declarations {
        let Ok(computed) = declaration.value.compute(&base.custom_properties, context) else {
            continue;
        };
        declares_timing |= declaration.longhand() == Some(*ANIMATION_TIMING_FUNCTION);
        registry::apply(&mut style, &computed.value);
    }
    // `animation-timing-function` inside a keyframe paces the movement away
    // from that key, in place of the one the animation states. It is a list
    // like every other, and a key is one moment, so the first entry is the one
    // that applies.
    let timing = declares_timing
        .then(|| style.animation_timing_function.first().copied())
        .flatten();
    (style, timing)
}

/// The longhands one block declares, in registry order and each only once.
///
/// A block that writes the same longhand twice - directly and through a
/// shorthand, say - has one value for it: the last declaration applied, which
/// is what [`block_style`] already settled.
fn declared_longhands(
    block: &KeyframeBlock,
) -> impl Iterator<Item = &'static UiPropertyDescriptor> + use<> {
    let mut ids: Vec<UiPropertyId> = block
        .declarations
        .iter()
        .filter_map(Declaration::longhand)
        .collect();
    ids.sort_by_key(|id| id.get());
    ids.dedup();
    ids.into_iter().filter_map(registry::descriptor)
}

/// `keys` with the ends CSS supplies for a track that was not written at them.
///
/// A property first written half way through a run moves there from the value
/// the element already had, and one last written before the end stays where it
/// was written for the rest of the run. That underlying value is what makes an
/// animation compose with the cascade rather than replace it.
fn filled(mut keys: Vec<Keyframe>, property: UiPropertyId, base: &ComputedStyle) -> Vec<Keyframe> {
    keys.sort_by(|left, right| left.offset.total_cmp(&right.offset));
    let Some(underlying) =
        registry::descriptor(property).and_then(|row| row.animatable_value(base))
    else {
        return keys;
    };
    if keys.first().is_some_and(|key| key.offset > 0.0) {
        keys.insert(0, implicit(0.0, underlying));
    }
    if keys.last().is_some_and(|key| key.offset < 1.0) {
        keys.push(implicit(1.0, underlying));
    }
    keys
}

/// One end CSS supplies, holding the value the element already had and paced by
/// whatever the animation says.
fn implicit(offset: f32, value: AnimatableValue) -> Keyframe {
    Keyframe {
        offset,
        value,
        timing: None,
    }
}

/// The identifier of `animation-timing-function`, which a keyframe reads
/// differently from every other longhand it may declare.
static ANIMATION_TIMING_FUNCTION: std::sync::LazyLock<UiPropertyId> =
    std::sync::LazyLock::new(|| {
        registry::longhand_id("animation-timing-function").expect("a canonical longhand")
    });

#[cfg(test)]
#[path = "tests/keyframes/mod.rs"]
mod tests;
