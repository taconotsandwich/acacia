// ---------------------------------------------------------------------------
// Playback controls: stop behavior, seeding, finished actions, emit overrides
// ---------------------------------------------------------------------------

/// What [`stop_with`](CpuParticleSystem3D::stop_with) does with the particles
/// that are alive when the emitter stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum StopBehavior {
    /// Stop emitting and let the live particles finish their lifetimes. The
    /// emitter is [`Finishing`](EmitterState::Finishing) until the last one
    /// dies, then [`Stopped`](EmitterState::Stopped).
    #[default]
    StopEmitting,
    /// Stop emitting and remove every live particle at once.
    StopEmittingAndClear,
}

/// Where an emitter's random sequence comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SeedMode {
    /// Use the authored `seed` as is: every play replays the same particles.
    #[default]
    Fixed,
    /// Draw a fresh seed, derived from the authored one, each time playback
    /// starts from [`Stopped`](EmitterState::Stopped) and on a restart that
    /// does not keep its seed, so repeated plays and copies of the same
    /// emitter differ.
    Random,
}

/// What happens to an emitter's node once the emitter finishes: it reached
/// [`Stopped`](EmitterState::Stopped) on its own because its emission ended
/// (or it was stopped with [`StopBehavior::StopEmitting`]) and its last
/// particle died.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum FinishedAction {
    /// Nothing; the emitter stays on its node, stopped.
    #[default]
    None,
    /// Deactivate the emitter's node (and its subtree), as
    /// `Commands::set_active(entity, false)` does.
    Disable,
    /// Despawn the emitter's node and its subtree.
    Destroy,
}

/// Per-call overrides for [`emit_with`](CpuParticleSystem3D::emit_with).
///
/// Each field left `None` takes the value the effect would give the particle
/// (its shape, start speed, lifetime, size, rotation and color). Build one
/// with [`new`](Self::new) and the `with_*` methods:
///
/// ```ignore
/// emitter.emit_with(8, EmitParams3D::new().with_position(hit).with_lifetime(0.5));
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct EmitParams<V> {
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
    /// Start rotation in radians.
    pub rotation: Option<f32>,
    /// Angular velocity in radians per second.
    pub angular_velocity: Option<f32>,
    /// Start color (linear RGBA).
    pub color: Option<Vec4>,
    /// Offset an overridden [`position`](Self::position) by the point the
    /// emitter's shape samples (rotated with the emitter), instead of
    /// replacing it.
    pub apply_shape_to_position: bool,
}

/// [`EmitParams`] for a 3D particle system.
#[cfg(feature = "particles3d")]
pub type EmitParams3D = EmitParams<Vec3>;
/// [`EmitParams`] for a 2D particle system.
#[cfg(feature = "particles2d")]
pub type EmitParams2D = EmitParams<Vec2>;

impl<V> Default for EmitParams<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> EmitParams<V> {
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

    /// Override the start rotation in radians.
    pub fn with_rotation(mut self, rotation: f32) -> Self {
        self.rotation = Some(rotation);
        self
    }

    /// Override the angular velocity in radians per second.
    pub fn with_angular_velocity(mut self, angular_velocity: f32) -> Self {
        self.angular_velocity = Some(angular_velocity);
        self
    }

    /// Override the start color (linear RGBA).
    pub fn with_color(mut self, color: Vec4) -> Self {
        self.color = Some(color);
        self
    }

    /// Offset the overridden position by the shape's sample instead of
    /// replacing it.
    pub fn with_shape_offset(mut self) -> Self {
        self.apply_shape_to_position = true;
        self
    }
}

/// A queued [`emit_with`](CpuParticleSystem3D::emit_with) call.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EmitRequest<V> {
    pub count: u32,
    pub params: EmitParams<V>,
}

/// Seeds handed out to [`SeedMode::Random`] emitters. A counter rather than
/// an entropy source, so a run that starts its emitters in the same order
/// replays the same seeds.
static RANDOM_SEEDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A fresh seed for a [`SeedMode::Random`] emitter whose authored seed is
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
