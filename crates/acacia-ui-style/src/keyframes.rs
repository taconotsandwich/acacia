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

use acacia_curve::{CurveKey, Ease};
use acacia_ui_api::UIPropertyId;
use acacia_value::Value;

use crate::animation::AnimationTarget;
use crate::animation::timeline::{Timeline, Track};
use crate::computed::ComputedStyle;
use crate::property::registry;
use crate::property::{FillMode, IterationCount, PlayState, PlaybackDirection};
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
    pub timing_function: Ease,
}

/// The value a list falls back to when it is empty, which the initial values
/// keep it from being.
const INITIAL_DURATION_SECS: f32 = 0.0;
const INITIAL_DELAY_SECS: f32 = 0.0;
const INITIAL_ITERATION_COUNT: IterationCount = IterationCount::Finite(1.0);
const INITIAL_DIRECTION: PlaybackDirection = PlaybackDirection::Normal;
const INITIAL_FILL: FillMode = FillMode::None;
const INITIAL_PLAY_STATE: PlayState = PlayState::Running;
const INITIAL_TIMING_FUNCTION: Ease = Ease::CSS_EASE;

/// The animations `style` declares: one per entry of `animation-name`, with the
/// other seven lists cycled to its length.
///
/// `animation-name` is the list that says how many animations there are, so an
/// element that declares durations and nothing else declares no animation.
pub fn animations(style: &ComputedStyle) -> impl Iterator<Item = Animation<'_>> {
    style.animation_name.iter().enumerate().map(|(index, name)| Animation {
        name: name.as_deref(),
        duration_secs: cycled(&style.animation_duration, index, INITIAL_DURATION_SECS),
        delay_secs: cycled(&style.animation_delay, index, INITIAL_DELAY_SECS),
        iteration_count: cycled(&style.animation_iteration_count, index, INITIAL_ITERATION_COUNT),
        direction: cycled(&style.animation_direction, index, INITIAL_DIRECTION),
        fill: cycled(&style.animation_fill_mode, index, INITIAL_FILL),
        play_state: cycled(&style.animation_play_state, index, INITIAL_PLAY_STATE),
        timing_function: cycled(&style.animation_timing_function, index, INITIAL_TIMING_FUNCTION),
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
    let mut blocks_by_offset: BTreeMap<u32, Vec<crate::specified::Declaration>> = BTreeMap::new();
    for block in &rule.blocks {
        let mut seen_offsets = Vec::with_capacity(block.offsets.len());
        for &raw_offset in &block.offsets {
            let offset = if raw_offset == 0.0 { 0.0 } else { raw_offset };
            let bits = offset.to_bits();
            if seen_offsets.contains(&bits) {
                continue;
            }
            seen_offsets.push(bits);
            blocks_by_offset
                .entry(bits)
                .or_default()
                .extend(block.declarations.iter().cloned());
        }
    }

    let mut tracks: BTreeMap<AnimationTarget, Vec<CurveKey<Value>>> = BTreeMap::new();
    for (offset_bits, declarations) in blocks_by_offset {
        let offset = f32::from_bits(offset_bits);
        let (style, timing) = block_declarations_style(&declarations, base, context);
        for target in declared_targets(&declarations) {
            let value = match &target {
                AnimationTarget::Longhand(id) => registry::descriptor(*id).and_then(|d| d.keyframe_value(&style)),
                AnimationTarget::MaterialProperty(name) => style.material_properties.get(name).cloned(),
            };
            let Some(value) = value else {
                continue;
            };
            tracks
                .entry(target)
                .or_default()
                .push(Track::key(offset, value, timing));
        }
    }

    let tracks: Vec<Track> = tracks
        .into_iter()
        .filter_map(|(target, keys)| {
            let keys = filled(keys, &target, base);
            Track::new(target, keys)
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

/// The style one keyframe offset's cascaded declarations describe, and the
/// pacing it gives the movement that leaves it.
///
/// The declarations are applied in source order over the element's own computed
/// style, so a keyframe that says `width: 50%` is worth what that declaration
/// would have been worth on the element, duplicate blocks at the same offset
/// cascade together, and a longhand the block leaves out keeps the value the
/// cascade gave it.
fn block_declarations_style(
    declarations: &[crate::specified::Declaration],
    base: &ComputedStyle,
    context: &units::Context,
) -> (ComputedStyle, Option<Ease>) {
    let mut style = base.clone();
    let mut declares_timing = false;
    for declaration in declarations {
        if declaration.longhand() == Some(*COLOR) {
            let _ = declaration
                .value
                .apply_to_style(&base.custom_properties, context, &mut style);
        }
    }
    for declaration in declarations {
        declares_timing |= declaration.longhand() == Some(*ANIMATION_TIMING_FUNCTION);
        if declaration.longhand() == Some(*COLOR) {
            continue;
        }
        let _ = declaration
            .value
            .apply_to_style(&base.custom_properties, context, &mut style);
    }
    style.sync_current_border_colors();
    // `animation-timing-function` inside a keyframe paces the movement away
    // from that key, in place of the one the animation states. It is a list
    // like every other, and a key is one moment, so the first entry is the one
    // that applies.
    let timing = declares_timing
        .then(|| style.animation_timing_function.first().copied())
        .flatten();
    (style, timing)
}

/// The longhands a keyframe offset's declarations declare, in registry order
/// and each only once.
///
/// Multiple declarations for the same longhand at one offset - across duplicate
/// blocks or through a shorthand - produce one key holding what was last
/// specified, which is what [`block_declarations_style`] already settled.
fn is_non_animatable_longhand(id: UIPropertyId) -> bool {
    registry::descriptor(id)
        .is_some_and(|row| row.name().starts_with("animation-") || row.name().starts_with("transition-"))
}

fn declared_targets(declarations: &[crate::specified::Declaration]) -> Vec<AnimationTarget> {
    let mut targets: Vec<AnimationTarget> = declarations
        .iter()
        .filter_map(|declaration| match declaration.target() {
            crate::specified::DeclarationTarget::Longhand(id) if !is_non_animatable_longhand(*id) => {
                Some(AnimationTarget::Longhand(*id))
            }
            crate::specified::DeclarationTarget::Longhand(_) => None,
            crate::specified::DeclarationTarget::MaterialProperty(name) => {
                Some(AnimationTarget::MaterialProperty(name.clone()))
            }
            crate::specified::DeclarationTarget::Custom(_) => None,
        })
        .collect();
    targets.sort();
    targets.dedup();
    targets
}

/// `keys` with the ends CSS supplies for a track that was not written at them.
fn filled(mut keys: Vec<CurveKey<Value>>, target: &AnimationTarget, base: &ComputedStyle) -> Vec<CurveKey<Value>> {
    keys.sort_by(|left, right| left.time.total_cmp(&right.time));
    let underlying = match target {
        AnimationTarget::Longhand(id) => registry::descriptor(*id).and_then(|row| row.keyframe_value(base)),
        AnimationTarget::MaterialProperty(name) => base.material_properties.get(name).cloned(),
    };
    let Some(underlying) = underlying else {
        return keys;
    };
    if keys.first().is_some_and(|key| key.time > 0.0) {
        keys.insert(0, Track::key(0.0, underlying.clone(), None));
    }
    if keys.last().is_some_and(|key| key.time < 1.0) {
        keys.push(Track::key(1.0, underlying, None));
    }
    keys
}

/// The identifier of `animation-timing-function`, which a keyframe reads
/// differently from every other longhand it may declare.
static ANIMATION_TIMING_FUNCTION: std::sync::LazyLock<UIPropertyId> =
    std::sync::LazyLock::new(|| registry::longhand_id("animation-timing-function").expect("a canonical longhand"));

static COLOR: std::sync::LazyLock<UIPropertyId> =
    std::sync::LazyLock::new(|| registry::longhand_id("color").expect("a canonical longhand"));

#[cfg(test)]
#[path = "tests/keyframes/mod.rs"]
mod tests;
