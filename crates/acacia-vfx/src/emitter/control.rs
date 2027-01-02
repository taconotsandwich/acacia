use acacia_core::Vector4;
use serde::{Deserialize, Serialize};

use crate::buffer::ParticleVec;

// ---------------------------------------------------------------------------
// Playback controls: stop behavior, seeding, finished actions, emit overrides
// ---------------------------------------------------------------------------

/// What `CpuParticleSystem3D::stop_with` does with the particles
/// that are alive when the emitter stops.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ParticleStopBehavior {
    /// Stop emitting and let the live particles finish their lifetimes. The
    /// emitter is [`Finishing`](crate::ParticleSystemState::Finishing) until the last one
    /// dies, then [`Stopped`](crate::ParticleSystemState::Stopped).
    #[default]
    StopEmitting,
    /// Stop emitting and remove every live particle at once.
    StopEmittingAndClear,
}

/// Where an emitter's random sequence comes from.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ParticleSeedMode {
    /// Use the authored `seed` as is: every play replays the same particles.
    #[default]
    Fixed,
    /// Draw a fresh seed, derived from the authored one, each time playback
    /// starts from [`Stopped`](crate::ParticleSystemState::Stopped) and on a restart that
    /// does not keep its seed, so repeated plays and copies of the same
    /// emitter differ.
    Random,
}

/// What happens to an emitter's node once the emitter finishes: it reached
/// [`Stopped`](crate::ParticleSystemState::Stopped) on its own because its emission ended
/// (or it was stopped with [`ParticleStopBehavior::StopEmitting`]) and its last
/// particle died.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ParticleFinishedAction {
    /// Nothing; the emitter stays on its node, stopped.
    #[default]
    None,
    /// Deactivate the emitter's node (and its subtree), as
    /// `Commands::set_active(entity, false)` does.
    Disable,
    /// Despawn the emitter's node and its subtree.
    Destroy,
}

/// Per-call overrides for `CpuParticleSystem3D::emit_with`.
///
/// Each field left `None` takes the value the effect would give the particle
/// (its shape, start speed, lifetime, size, rotation and color, and no custom
/// data). Build one
/// with [`new`](Self::new) and the `with_*` methods:
///
/// ```ignore
/// emitter.emit_with(8, ParticleEmitParams3D::new().with_position(hit).with_lifetime(0.5))?;
/// ```
///
/// `V` is the position type, `R` the rotation and `S` the angular velocity,
/// as in [`Particle`](crate::Particle).
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ParticleEmitParams<V, R, S> {
    /// World-space spawn position. Replaces the shape's position unless
    /// [`apply_shape_to_position`](Self::apply_shape_to_position) is set.
    pub position: Option<V>,
    /// World-space start velocity. Replaces the shape direction times the
    /// start speed, and any inherited emitter velocity.
    pub velocity: Option<V>,
    /// Lifetime in seconds.
    pub lifetime: Option<f32>,
    /// Start size.
    pub size: Option<f32>,
    /// Start orientation: a unit quaternion in 3D, an angle in radians
    /// (counterclockwise) in 2D.
    pub rotation: Option<R>,
    /// Angular velocity in radians per second: about each axis of the
    /// particle's own frame in 3D, counterclockwise in 2D.
    pub angular_velocity: Option<S>,
    /// Start color (linear RGBA).
    pub color: Option<Vector4>,
    /// The particle's custom data.
    pub custom_data: Option<Vector4>,
    /// Offset an overridden [`position`](Self::position) by the point the
    /// emitter's shape samples (rotated with the emitter), instead of
    /// replacing it.
    pub apply_shape_to_position: bool,
}

impl<V, R, S> Default for ParticleEmitParams<V, R, S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V, R, S> ParticleEmitParams<V, R, S> {
    /// No overrides: the particles spawn exactly as the effect's own emission
    /// would spawn them.
    pub const fn new() -> Self {
        Self {
            position: None,
            velocity: None,
            lifetime: None,
            size: None,
            rotation: None,
            angular_velocity: None,
            color: None,
            custom_data: None,
            apply_shape_to_position: false,
        }
    }

    /// Override the spawn position (world space).
    pub fn with_position(mut self, position: V) -> Self {
        self.position = Some(position);
        self
    }

    /// Override the start velocity (world space).
    pub fn with_velocity(mut self, velocity: V) -> Self {
        self.velocity = Some(velocity);
        self
    }

    /// Override the lifetime in seconds.
    pub fn with_lifetime(mut self, lifetime: f32) -> Self {
        self.lifetime = Some(lifetime);
        self
    }

    /// Override the start size.
    pub fn with_size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }

    /// Override the start orientation.
    pub fn with_rotation(mut self, rotation: R) -> Self {
        self.rotation = Some(rotation);
        self
    }

    /// Override the angular velocity in radians per second.
    pub fn with_angular_velocity(mut self, angular_velocity: S) -> Self {
        self.angular_velocity = Some(angular_velocity);
        self
    }

    /// Override the start color (linear RGBA).
    pub fn with_color(mut self, color: Vector4) -> Self {
        self.color = Some(color);
        self
    }

    /// Give the particles custom data.
    pub fn with_custom_data(mut self, custom_data: Vector4) -> Self {
        self.custom_data = Some(custom_data);
        self
    }

    /// Whether the overridden position is offset by the shape's sample instead
    /// of replacing it.
    pub fn with_apply_shape_to_position(mut self, apply_shape_to_position: bool) -> Self {
        self.apply_shape_to_position = apply_shape_to_position;
        self
    }
}

/// Whether every override in `params` is one a particle can spawn with.
pub(crate) fn emit_params_are_valid<V: ParticleVec>(params: &EmitParamsOf<V>) -> bool {
    let finite = |lanes: &[f32]| lanes.iter().all(|lane| lane.is_finite());
    params.position.is_none_or(|position| position.to_vec3().is_finite())
        && params.velocity.is_none_or(|velocity| velocity.to_vec3().is_finite())
        && params
            .lifetime
            .is_none_or(|lifetime| lifetime.is_finite() && lifetime > 0.0)
        && params.size.is_none_or(|size| size.is_finite() && size >= 0.0)
        && params
            .rotation
            .is_none_or(|rotation| finite(&V::rotation_lanes(rotation)))
        && params.angular_velocity.is_none_or(|spin| finite(&V::spin_lanes(spin)))
        && params.color.is_none_or(|color| color.is_finite())
        && params.custom_data.is_none_or(|data| data.is_finite())
}

/// A queued `CpuParticleSystem3D::emit_with` call.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EmitRequest<V: ParticleVec> {
    pub count: u32,
    pub params: EmitParamsOf<V>,
}

/// The emit overrides of a system whose positions are `V`.
pub(crate) type EmitParamsOf<V> = ParticleEmitParams<V, <V as ParticleVec>::Rotation, <V as ParticleVec>::Spin>;

/// Seeds handed out to [`ParticleSeedMode::Random`] emitters. A counter rather than
/// an entropy source, so a run that starts its emitters in the same order
/// replays the same seeds.
static RANDOM_SEEDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A fresh seed for a [`ParticleSeedMode::Random`] emitter whose authored seed is
/// `seed`.
pub(crate) fn draw_random_seed(seed: u64) -> u64 {
    let draw = RANDOM_SEEDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    splitmix64(seed ^ splitmix64(draw))
}

/// The SplitMix64 finalizer: a fast, well-mixed 64-bit hash.
fn splitmix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
