//! How long an effect emits, whether it loops, and the space it simulates in.

use serde::{Deserialize, Serialize};

use crate::value::ParticleValue;

/// The coordinate frame particles live in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SimulationSpace {
    /// Particles are placed in the world when they spawn and stay there as the
    /// emitter moves (smoke trailing a moving torch).
    #[default]
    World,
    /// Particles live in the emitter's frame and move, turn, and stay attached
    /// with it (a halo around a character). Inherited emitter velocity has no
    /// effect in this space.
    Local,
}

fn default_looping() -> bool {
    true
}

fn default_max_particles() -> u32 {
    1000
}

/// Emission timing and the particle cap.
///
/// An emitter plays one *cycle* of `duration` seconds after an optional
/// `start_delay`. A looping emitter starts the next cycle at once (bursts fire
/// again); a non-looping one stops emitting and finishes when its last
/// particle dies. Without a `duration` an emitter emits until it is stopped,
/// and bursts fire at their absolute time since play.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct LifecycleConfig {
    /// Length of one emission cycle in seconds; `None` emits forever.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<f32>,
    /// Whether a finished cycle starts again. Ignored without a `duration`.
    #[serde(default = "default_looping")]
    pub looping: bool,
    /// Seconds between play and the first emission, drawn once per play.
    pub start_delay: ParticleValue<f32>,
    /// Start a looping, finite emitter as if it had already run one full
    /// cycle, so it appears in its steady state on its first frame.
    pub prewarm: bool,
    /// The frame particles are simulated in.
    pub simulation_space: SimulationSpace,
    /// Hard cap on simultaneously live particles. An emitter component can
    /// override it per instance.
    #[serde(default = "default_max_particles")]
    pub max_particles: u32,
}

impl Default for LifecycleConfig {
    fn default() -> Self {
        Self {
            duration: None,
            looping: default_looping(),
            start_delay: ParticleValue::Constant(0.0),
            prewarm: false,
            simulation_space: SimulationSpace::World,
            max_particles: default_max_particles(),
        }
    }
}

impl LifecycleConfig {
    /// The cycle length, when the effect has a usable one (finite and
    /// positive).
    pub fn cycle_length(&self) -> Option<f32> {
        self.duration
            .filter(|duration| duration.is_finite() && *duration > 0.0)
    }
}
