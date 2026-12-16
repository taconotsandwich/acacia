//! What the `transition-*` longhands say: which longhands move, how long the
//! movement takes, how long it waits first, and how it is paced.
//!
//! CSS states those four things as four independent lists. `transition-property`
//! is the one that says how many transitions an element declares; the other
//! three are read at the same index and cycle when they are shorter, so
//! `transition-property: opacity, color` with `transition-duration: 1s` gives
//! both properties a one-second movement. Reading them is what [`transitions`]
//! is for: nothing else pairs the lists up, so there is one normalization
//! rather than one per reader.

use acacia_curve::Ease;
use acacia_ui_api::UIPropertyId;
use serde::{Deserialize, Serialize};

use crate::computed::ComputedStyle;

/// The longhands one entry of `transition-property` moves.
///
/// Authored names are resolved to canonical longhand identifiers while parsing,
/// so nothing downstream matches property names as strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransitionTarget {
    /// `all`: every longhand and custom material property that interpolates.
    All,
    /// The longhands one authored name covers: itself when it names a longhand,
    /// every longhand it writes when it names a shorthand.
    Longhands(Vec<UIPropertyId>),
    /// A custom material property (`material-<name>`).
    MaterialProperty(String),
}

impl TransitionTarget {
    /// Whether this entry moves the longhand `id`.
    pub fn matches(&self, id: UIPropertyId) -> bool {
        match self {
            Self::All => true,
            Self::Longhands(ids) => ids.contains(&id),
            Self::MaterialProperty(_) => false,
        }
    }

    /// Whether this entry moves the custom material property `property`.
    pub fn matches_material(&self, property: &str) -> bool {
        match self {
            Self::All => true,
            Self::Longhands(_) => false,
            Self::MaterialProperty(name) => name == property,
        }
    }
}

/// One declared transition: the four lists read at one index.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transition<'a> {
    /// The longhands this entry moves.
    pub target: &'a TransitionTarget,
    /// How long the movement takes once it starts.
    pub duration_secs: f32,
    /// How long the movement waits before it starts. A negative delay starts
    /// the movement already in progress.
    pub delay_secs: f32,
    /// How the movement is paced.
    pub timing_function: Ease,
}

impl Transition<'_> {
    /// The span this entry covers, which is what decides whether it is a
    /// movement at all: a transition whose duration a negative delay has
    /// already used up has nothing left to show.
    pub fn combined_duration_secs(&self) -> f32 {
        self.duration_secs + self.delay_secs
    }

    /// Whether this entry describes a movement rather than an instant change.
    ///
    /// CSS starts a transition only where the duration and the delay together
    /// leave something to wait for, so the initial `0s` starts nothing and a
    /// negative delay that has used the whole duration up starts nothing
    /// either. A delayed change with no duration is still a movement: what it
    /// has to show is the wait.
    pub fn is_movement(&self) -> bool {
        self.combined_duration_secs() > 0.0
    }
}

/// The value a list falls back to when it is empty, which the initial values
/// keep it from being.
const INITIAL_DURATION_SECS: f32 = 0.0;
const INITIAL_DELAY_SECS: f32 = 0.0;
const INITIAL_TIMING_FUNCTION: Ease = Ease::CSS_EASE;

/// The transitions `style` declares: one per entry of `transition-property`,
/// with the other three lists cycled to its length.
pub fn transitions(style: &ComputedStyle) -> impl Iterator<Item = Transition<'_>> {
    style
        .transition_property
        .iter()
        .enumerate()
        .map(|(index, target)| Transition {
            target,
            duration_secs: cycled(&style.transition_duration, index, INITIAL_DURATION_SECS),
            delay_secs: cycled(&style.transition_delay, index, INITIAL_DELAY_SECS),
            timing_function: cycled(&style.transition_timing_function, index, INITIAL_TIMING_FUNCTION),
        })
}

/// Whether `style` declares any transition that takes time.
///
/// The initial value declares one entry covering every property and giving it
/// no time, so a style that says nothing about transitions still has a list to
/// read. This is the cheap question a restyle asks before it looks for
/// movements property by property.
pub fn declares_movement(style: &ComputedStyle) -> bool {
    transitions(style).any(|transition| transition.is_movement())
}

/// The transition that governs `property`, which is the last entry naming it:
/// an element that lists a property twice is animated the way it said last.
pub fn transition_for(style: &ComputedStyle, property: UIPropertyId) -> Option<Transition<'_>> {
    transitions(style)
        .filter(|transition| transition.target.matches(property))
        .last()
}

/// The transition that governs the custom material property `property`, if any.
pub fn transition_for_material<'a>(style: &'a ComputedStyle, property: &str) -> Option<Transition<'a>> {
    transitions(style)
        .filter(|transition| transition.target.matches_material(property))
        .last()
}

/// The entry of `list` at `index`, cycling once the list runs out.
fn cycled<T: Copy>(list: &[T], index: usize, initial: T) -> T {
    match list.is_empty() {
        true => initial,
        false => list[index % list.len()],
    }
}

#[cfg(test)]
#[path = "tests/transition/mod.rs"]
mod tests;
