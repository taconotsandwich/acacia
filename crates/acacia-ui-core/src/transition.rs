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

use acacia_ui_style::ComputedStyle;
use acacia_ui_style::animation::ease;
use acacia_ui_style::property::registry::{self, UiPropertyDescriptor};
use acacia_ui_style::transition::transition_for;

pub use acacia_ui_style::animation::{AnimatableValue, Segment};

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
    reversing_adjusted_start: AnimatableValue,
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
            reversing_adjusted_start: segment.start,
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
            false => ease(self.segment.timing, self.segment.progress(elapsed)),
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
    detect_transitions_where(
        old_style,
        new_style,
        existing,
        time_secs,
        reduced_motion,
        |_| true,
    )
}

/// Reconcile only the longhands the caller allows CSS transitions to own.
pub fn detect_transitions_where(
    old_style: &ComputedStyle,
    new_style: &ComputedStyle,
    existing: &mut Vec<TransitionState>,
    time_secs: f64,
    reduced_motion: bool,
    accepts: impl Fn(acacia_ui_style::UiPropertyId) -> bool,
) -> Vec<TransitionState> {
    if reduced_motion {
        return std::mem::take(existing);
    }
    let mut stopped = Vec::new();
    for row in registry::longhands() {
        if !accepts(row.id()) {
            continue;
        }
        let running = existing
            .iter()
            .position(|active| active.segment.property == row.id());
        let outcome = movement_for(
            row,
            old_style,
            new_style,
            running.map(|position| &existing[position]),
            time_secs,
        );
        match outcome {
            Outcome::Keep => continue,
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
    stopped
}

/// What the restyle from `old_style` to `new_style` does to `row`'s movement,
/// given the movement `running` for it now.
fn movement_for(
    row: &UiPropertyDescriptor,
    old_style: &ComputedStyle,
    new_style: &ComputedStyle,
    running: Option<&TransitionState>,
    time_secs: f64,
) -> Outcome {
    // The entry that governs this longhand, which is the last one naming it.
    // A longhand nothing names any more stops where the cascade put it.
    let Some(declared) = transition_for(new_style, row.id()) else {
        return Outcome::Cancel;
    };

    // A discrete longhand has no value to blend, and neither has one whose
    // value has no numeric form this frame, such as `auto` or a percentage
    // layout has not resolved. CSS transitions move interpolable values only,
    // so a change in anything else applies at once even where it is listed.
    let (Some(old_value), Some(new_value)) = (
        row.animatable_value(old_style),
        row.animatable_value(new_style),
    ) else {
        return Outcome::Cancel;
    };

    match running {
        // Already heading there: a restyle that does not change where this
        // longhand ends up leaves the movement it started alone.
        Some(active) if active.segment.end == new_value => return Outcome::Keep,
        None if old_value == new_value => return Outcome::Keep,
        _ => {}
    }

    // An entry with no time in it describes a change rather than a movement,
    // which includes a negative delay long enough to have used the whole
    // duration up before the change was made.
    if !declared.is_movement() {
        return Outcome::Cancel;
    }

    // A movement that interrupts one already running starts from the value on
    // screen, which comes from the same sampler the tick reads rather than a
    // second copy of the interpolation.
    let (start, reversing_adjusted_start, factor) = match running {
        Some(active) => {
            let current = active.segment.value_at(active.elapsed(time_secs));
            match active.reversing_adjusted_start == new_value {
                true => (
                    current,
                    active.segment.end,
                    reversing_shortening_factor(active, time_secs),
                ),
                false => (current, current, 1.0),
            }
        }
        None => (old_value, old_value, 1.0),
    };

    Outcome::Start(TransitionState {
        segment: Segment {
            property: row.id(),
            start,
            end: new_value,
            duration_secs: declared.duration_secs * factor,
            timing: declared.timing_function,
        },
        start_time_secs: time_secs,
        // A negative delay is shortened along with the duration, so a reversal
        // starts as far into itself as the movement it undoes had got.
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
