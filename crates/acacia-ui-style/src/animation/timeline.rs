//! An animation as the runtime holds it: the keys each longhand moves
//! through, and the timing that decides which pair of them a moment falls
//! between.
//!
//! Authored `@keyframes` and `animation-*` declarations are compiled into this
//! shape once, so nothing that runs a frame reads authored syntax. What a
//! timeline does with a moment is turn it into [`Segment`]s, which is the one
//! record [`crate::animation::sample`] knows how to write: a keyframe track is
//! a run of segments exactly as a transition is a single one. Nothing here
//! interpolates a value or reads a property's damage; there is one
//! interpolator, and this is one of its callers.

use std::sync::Arc;

use acacia_curve::{CurveKey, Ease, ValueCurve};
use acacia_ui_api::UiPropertyId;
use acacia_value::Value;

use crate::animation::{AnimatableValue, Segment};
use crate::property::{Color, FillMode, IterationCount, PlaybackDirection};

/// Convert an animatable property value to a dynamic [`Value`].
pub(crate) fn to_curve_value(value: AnimatableValue) -> Value {
    match value {
        AnimatableValue::Float(v) => Value::Float(f64::from(v)),
        AnimatableValue::Color(c) => Value::Color(acacia_core::Color::new(c.r, c.g, c.b, c.a)),
    }
}

/// Read an animatable property value back out of a dynamic [`Value`].
pub(crate) fn from_curve_value(value: &Value) -> AnimatableValue {
    match value {
        Value::Float(v) => AnimatableValue::Float(*v as f32),
        Value::Color(c) => AnimatableValue::Color(Color {
            r: c.r,
            g: c.g,
            b: c.b,
            a: c.a,
        }),
        _ => AnimatableValue::Float(0.0),
    }
}

/// One longhand's compiled keys, in the order a run passes through them.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    property: UiPropertyId,
    curve: ValueCurve,
}

impl Track {
    /// A track moving `property` through `keys`.
    ///
    /// The keys are put in offset order here, so no reader has to trust the
    /// order they were authored in. `None` for a track with no keys at all: a
    /// track with nothing to say is not one.
    pub fn new(property: UiPropertyId, keys: Vec<CurveKey<Value>>) -> Option<Self> {
        if keys.is_empty() {
            return None;
        }
        Some(Self {
            property,
            curve: ValueCurve::from_keys(keys),
        })
    }

    /// Build a single track keyframe from a CSS offset, animatable value, and optional ease.
    pub fn key(offset: f32, value: AnimatableValue, ease: Option<Ease>) -> CurveKey<Value> {
        CurveKey {
            time: offset,
            value: to_curve_value(value),
            in_tangent: None,
            out_tangent: None,
            ease,
        }
    }

    /// The longhand this track moves.
    pub fn property(&self) -> UiPropertyId {
        self.property
    }

    /// Underlying canonical curve storing keys and per-key timing.
    pub fn curve(&self) -> &ValueCurve {
        &self.curve
    }

    /// The keys, in offset order.
    pub fn keys(&self) -> &[CurveKey<Value>] {
        self.curve.as_keys().unwrap_or(&[])
    }

    /// The movement `progress` through a run falls in, and how far into that
    /// movement it is, given that a run takes `run_secs`.
    ///
    /// Before its first key and after its last one a track holds that key's
    /// value: the keys are everything the track knows, and a run that reaches
    /// past them has nothing further to say. Which is also why a track of one
    /// key is a constant rather than an error.
    fn segment_at(&self, progress: f32, run_secs: f32, timing: Ease) -> (Segment, f32) {
        let keys = self.keys();
        let index = self.curve.step_index(progress);
        let start = &keys[index];
        let end = keys.get(index + 1).unwrap_or(start);
        let segment = Segment {
            property: self.property,
            start: from_curve_value(&start.value),
            end: from_curve_value(&end.value),
            duration_secs: (end.time - start.time).max(0.0) * run_secs,
            timing: start.ease.unwrap_or(timing),
        };
        (segment, (progress - start.time) * run_secs)
    }
}

/// One animation as it stands on an element: the keys it moves through, and
/// the timing the element's own declarations give them.
///
/// The tracks come from a `@keyframes` rule and are shared by every element
/// that names it; everything else is per element, because that is where CSS
/// puts it.
#[derive(Debug, Clone, PartialEq)]
pub struct Timeline {
    /// What the animation moves, one track per longhand.
    pub tracks: Arc<[Track]>,
    /// How long one run takes.
    pub duration_secs: f32,
    /// How long the animation waits before its first run. A negative delay
    /// starts it already part way through.
    pub delay_secs: f32,
    /// How many runs there are.
    pub iteration_count: IterationCount,
    /// Which way round each run plays.
    pub direction: PlaybackDirection,
    /// What the animation writes outside its runs.
    pub fill: FillMode,
    /// The pacing a key that states none of its own takes.
    pub timing: Ease,
}

impl Timeline {
    /// An animation that runs `tracks` once over `duration_secs`, with every
    /// other part of its timing left at the value CSS starts it at.
    pub fn new(tracks: impl Into<Arc<[Track]>>, duration_secs: f32) -> Self {
        Self {
            tracks: tracks.into(),
            duration_secs,
            delay_secs: 0.0,
            iteration_count: IterationCount::default(),
            direction: PlaybackDirection::default(),
            fill: FillMode::default(),
            timing: Ease::EASE,
        }
    }

    /// How far through a run this animation stands `elapsed_secs` after it was
    /// started, or `None` when it has nothing to write at that moment.
    ///
    /// Time is counted from the moment the animation was mounted, so the delay
    /// is inside `elapsed_secs` rather than before it. What happens on either
    /// side of the runs is the fill mode's to answer: the initial `none` writes
    /// nothing while the animation waits and nothing once it is over, which is
    /// what leaves the cascaded value showing.
    pub fn progress_at(&self, elapsed_secs: f32) -> Option<f32> {
        let local_secs = elapsed_secs - self.delay_secs;
        if local_secs < 0.0 {
            return self.fill.fills_before().then(|| self.directed(0.0, 0.0));
        }
        let runs = self.iteration_count.count();
        // A run with no duration is over the moment it starts, and so is every
        // run after it: what is left of such an animation is only its end.
        let elapsed_runs = match self.duration_secs > 0.0 {
            true => local_secs / self.duration_secs,
            false => f32::INFINITY,
        };
        if elapsed_runs >= runs {
            let (iteration, progress) = self.last_run();
            return self.fill.fills_after().then(|| self.directed(iteration, progress));
        }
        let iteration = elapsed_runs.floor();
        Some(self.directed(iteration, elapsed_runs - iteration))
    }

    /// Whether the animation still has a run to play after `elapsed_secs`.
    ///
    /// An animation that is over may still have something to write - that is
    /// what a `forwards` fill is - but it has nothing further to move through,
    /// so this is the question a frame asks to know whether sampling it again
    /// can produce a different value.
    pub fn running_at(&self, elapsed_secs: f32) -> bool {
        let local_secs = elapsed_secs - self.delay_secs;
        if local_secs < 0.0 {
            return true;
        }
        match self.duration_secs > 0.0 {
            true => local_secs / self.duration_secs < self.iteration_count.count(),
            false => false,
        }
    }

    /// What to hand the sampler at `elapsed_secs`: one segment per track, with
    /// how far into it the moment falls.
    ///
    /// Empty when the animation has nothing to write then, which is how a
    /// caller learns to leave the cascaded value alone rather than being given
    /// a value to write over it.
    pub fn segments_at(&self, elapsed_secs: f32) -> impl Iterator<Item = (Segment, f32)> + '_ {
        let progress = self.progress_at(elapsed_secs);
        self.tracks.iter().filter_map(move |track| {
            let progress = progress?;
            Some(track.segment_at(progress, self.duration_secs, self.timing))
        })
    }

    /// The run the animation ends in, and how far into that run its end falls.
    ///
    /// A whole number of runs ends at the end of the last one; a fractional
    /// count stops part way through the run it names, which is the run whose
    /// direction the ending value is read in.
    fn last_run(&self) -> (f32, f32) {
        let runs = self.iteration_count.count();
        if runs <= 0.0 || runs.is_nan() {
            // An animation asked for no runs at all ends where it would have
            // begun.
            return (0.0, 0.0);
        }
        if !runs.is_finite() {
            // Reachable only for an endless animation whose runs take no time,
            // which is over at the end of a first run it never had to play.
            return (0.0, 1.0);
        }
        let whole = runs.floor();
        match runs > whole {
            true => (whole, runs - whole),
            false => (whole - 1.0, 1.0),
        }
    }

    /// `progress` through run number `iteration`, turned around when the
    /// direction says that run plays backwards.
    fn directed(&self, iteration: f32, progress: f32) -> f32 {
        match self.direction.reverses(iteration) {
            true => 1.0 - progress,
            false => progress,
        }
    }
}

#[cfg(test)]
#[path = "../tests/animation/timeline.rs"]
mod tests;
