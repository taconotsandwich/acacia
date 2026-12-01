//! CSS transitions: when a computed value starts moving, and what it moves.
//!
//! A transition is one [`Segment`] plus the moment it started and how long it
//! waits first. Everything about the movement itself - the interpolated value,
//! its pacing, what writing it costs - belongs to `acacia_ui_style::animation`,
//! which every animation shares; which longhands a style moves, for how long
//! and how paced belongs to `acacia_ui_style::transition`, which is the one
//! reader of the four `transition-*` lists. What is left here is the decision
//! this module owns: when a movement begins, and what happens to the one that
//! was already running.

use std::collections::HashMap;

use std::collections::BTreeSet;

use acacia_ui_style::ComputedStyle;
use acacia_ui_style::animation::AnimationTarget;
use acacia_ui_style::property::registry::{self, UiPropertyDescriptor};
use acacia_ui_style::transition::{Transition, transition_for, transition_for_material};

use acacia_value::Value;

pub use acacia_ui_style::animation::Segment;

/// State of an active CSS transition for a single property on a single node.
#[derive(Debug, Clone)]
pub struct TransitionState {
    /// What the transition moves and how, in the one record every animation
    /// hands to the sampler.
    pub segment: Segment,
    /// When the movement was started, on the clock the transition tick reads.
    pub start_time_secs: f64,
    /// How long the movement waits after that before it moves. A negative
    /// delay starts it already part way through.
    pub delay_secs: f32,
    /// The value this movement counts as having come from when it is asked to
    /// reverse. It is the start value, except for a reversal, where it is the
    /// value the movement being reversed was heading for.
    reversing_adjusted_start: Value,
    /// How much of a full duration this movement takes, which is less than all
    /// of it when it is undoing one that had not finished.
    reversing_shortening_factor: f32,
    /// Whether a frame has seen this movement past its delay.
    begun: bool,
}

impl TransitionState {
    /// A movement of `segment` started at `start_time_secs` that waits
    /// `delay_secs` first.
    pub fn new(segment: Segment, start_time_secs: f64, delay_secs: f32) -> Self {
        Self {
            reversing_adjusted_start: segment.start.clone(),
            reversing_shortening_factor: 1.0,
            segment,
            start_time_secs,
            delay_secs,
            begun: false,
        }
    }

    /// Whether `time_secs` is the first moment a frame sees this movement past
    /// its delay, remembering that one has.
    ///
    /// It answers yes once, on the frame the movement begins, which is the
    /// frame that reports it beginning.
    pub fn begins(&mut self, time_secs: f64) -> bool {
        let begins = !self.begun && self.elapsed(time_secs) >= 0.0;
        self.begun |= begins;
        begins
    }

    /// Whether a frame has seen this movement begin.
    pub fn begun(&self) -> bool {
        self.begun
    }

    /// Whether this movement has reached its end value by `time_secs`.
    pub fn finished(&self, time_secs: f64) -> bool {
        let elapsed = self.elapsed(time_secs);
        elapsed >= 0.0 && self.segment.progress(elapsed) >= 1.0
    }

    /// How long this transition has been moving at `time_secs`, which is
    /// negative for as long as it is still waiting out its delay.
    pub fn elapsed(&self, time_secs: f64) -> f32 {
        (time_secs - self.start_time_secs) as f32 - self.delay_secs
    }

    /// Where this movement's pacing stands at `time_secs`. A movement that has
    /// not begun stands at its start whatever its pacing says.
    fn eased_progress(&self, time_secs: f64) -> f32 {
        let elapsed = self.elapsed(time_secs);
        match elapsed < 0.0 {
            true => 0.0,
            false => self.segment.timing.evaluate(self.segment.progress(elapsed)),
        }
    }
}

/// Active transitions for a canvas, keyed by DOM node index.
pub type ActiveTransitions = HashMap<u32, Vec<TransitionState>>;

/// What a restyle does to one longhand's movement.
enum Outcome {
    /// Leave things as they are.
    Keep,
    /// Stop any movement: the value the cascade produced applies at once.
    Cancel,
    /// Replace any movement with this one.
    Start(TransitionState),
}

/// Given old and new styles, start a transition for every interpolating
/// longhand that changed and that the new style declares a movement for, and
/// stop the ones the new style no longer moves.
///
/// Which longhands interpolate, and what value each one moves, comes from the
/// property registry; how long a movement takes comes from the four
/// `transition-*` lists. This function only decides when a move begins, what
/// it starts from when it interrupts one already running, and when a change
/// applies at once instead.
///
/// `reduced_motion` is the reader's own answer to `prefers-reduced-motion`:
/// it is honoured by giving them the value rather than the movement.
///
/// Answers the movements the restyle stopped or replaced, which is what a
/// caller reports a cancellation from.
pub fn detect_transitions(
    old_style: &ComputedStyle,
    new_style: &ComputedStyle,
    existing: &mut Vec<TransitionState>,
    time_secs: f64,
    reduced_motion: bool,
) -> Vec<TransitionState> {
    detect_transitions_where(old_style, new_style, existing, time_secs, reduced_motion, |_| true)
}

/// Reconcile only the longhands the caller allows CSS transitions to own.
pub fn detect_transitions_where(
    old_style: &ComputedStyle,
    new_style: &ComputedStyle,
    existing: &mut Vec<TransitionState>,
    time_secs: f64,
    reduced_motion: bool,
    accepts: impl Fn(&AnimationTarget) -> bool,
) -> Vec<TransitionState> {
    if reduced_motion {
        return std::mem::take(existing);
    }
    let mut stopped = Vec::new();
    for row in registry::longhands() {
        let target = AnimationTarget::Longhand(row.id());
        if !accepts(&target) {
            continue;
        }
        let running = existing.iter().position(|active| active.segment.target == target);
        let outcome = movement_for_row(
            row,
            old_style,
            new_style,
            running.map(|position| &existing[position]),
            time_secs,
        );
        apply_outcome(outcome, running, existing, &mut stopped);
    }
    let material_names: BTreeSet<&str> = old_style
        .material_properties
        .keys()
        .chain(new_style.material_properties.keys())
        .map(String::as_str)
        .collect();
    for name in material_names {
        let target = AnimationTarget::MaterialProperty(name.to_owned());
        if !accepts(&target) {
            continue;
        }
        let running = existing.iter().position(|active| active.segment.target == target);
        let outcome = movement_for_values(
            target,
            transition_for_material(new_style, name),
            old_style.material_properties.get(name).cloned(),
            new_style.material_properties.get(name).cloned(),
            running.map(|position| &existing[position]),
            time_secs,
        );
        apply_outcome(outcome, running, existing, &mut stopped);
    }
    stopped
}

fn apply_outcome(
    outcome: Outcome,
    running: Option<usize>,
    existing: &mut Vec<TransitionState>,
    stopped: &mut Vec<TransitionState>,
) {
    match outcome {
        Outcome::Keep => {}
        Outcome::Cancel => {
            if let Some(position) = running {
                stopped.push(existing.remove(position));
            }
        }
        Outcome::Start(state) => {
            if let Some(position) = running {
                stopped.push(existing.remove(position));
            }
            existing.push(state);
        }
    }
}

/// What the restyle from `old_style` to `new_style` does to `row`'s movement,
/// given the movement `running` for it now.
fn movement_for_row(
    row: &UiPropertyDescriptor,
    old_style: &ComputedStyle,
    new_style: &ComputedStyle,
    running: Option<&TransitionState>,
    time_secs: f64,
) -> Outcome {
    movement_for_values(
        AnimationTarget::Longhand(row.id()),
        transition_for(new_style, row.id()),
        row.animatable_value(old_style),
        row.animatable_value(new_style),
        running,
        time_secs,
    )
}

fn movement_for_values(
    target: AnimationTarget,
    declared: Option<Transition<'_>>,
    old_value: Option<Value>,
    new_value: Option<Value>,
    running: Option<&TransitionState>,
    time_secs: f64,
) -> Outcome {
    let Some(declared) = declared else {
        return Outcome::Cancel;
    };
    let (Some(old_value), Some(new_value)) = (old_value, new_value) else {
        return Outcome::Cancel;
    };
    match running {
        Some(active) if active.segment.end == new_value => return Outcome::Keep,
        None if old_value == new_value => return Outcome::Keep,
        _ => {}
    }
    if !declared.is_movement() {
        return Outcome::Cancel;
    }
    let (start, reversing_adjusted_start, factor) = match running {
        Some(active) => {
            let current = active.segment.value_at(active.elapsed(time_secs));
            match active.reversing_adjusted_start == new_value {
                true => (
                    current,
                    active.segment.end.clone(),
                    reversing_shortening_factor(active, time_secs),
                ),
                false => (current.clone(), current, 1.0),
            }
        }
        None => (old_value.clone(), old_value, 1.0),
    };
    Outcome::Start(TransitionState {
        segment: Segment {
            target,
            start,
            end: new_value,
            duration_secs: declared.duration_secs * factor,
            timing: declared.timing_function,
        },
        start_time_secs: time_secs,
        delay_secs: match declared.delay_secs < 0.0 {
            true => declared.delay_secs * factor,
            false => declared.delay_secs,
        },
        reversing_adjusted_start,
        reversing_shortening_factor: factor,
        begun: false,
    })
}

/// How much of a full duration a movement that reverses `active` takes.
///
/// CSS calls this the reversing shortening factor: undoing a movement that is
/// a quarter of the way through takes a quarter of the duration. It is what
/// keeps a pointer moved on and off an element from leaving the value further
/// behind on every pass, and it compounds, so reversing a reversal is measured
/// against what is actually left to undo.
fn reversing_shortening_factor(active: &TransitionState, time_secs: f64) -> f32 {
    let progress = active.eased_progress(time_secs);
    let factor = active.reversing_shortening_factor;
    (progress * factor + (1.0 - factor)).abs().clamp(0.0, 1.0)
}

#[cfg(test)]
#[path = "tests/transition/mod.rs"]
mod tests;
