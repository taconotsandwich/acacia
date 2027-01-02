use acacia_core::Vector4;

use crate::buffer::{MAX_PARTICLE_CAPACITY, ParticleInit, ParticleVec};
use crate::events::kit::ParticleEvents;
use crate::random::particle_seed;
use crate::space::SimVec;

use super::core::EmitterCore;

// ---------------------------------------------------------------------------
// Per-particle read and write (CPU backend)
// ---------------------------------------------------------------------------

/// One particle's state, as `particles`
/// reports it and `set_particles`
/// takes it. Positions and velocities are in world space.
///
/// `V` is the position type, `R` the rotation and `S` the angular velocity:
/// `Vector3`, `Quaternion` and `Vector3` for a 3D system, `Vector2`, `f32` and `f32` for a
/// 2D one.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Particle<V, R, S> {
    /// World-space position.
    pub position: V,
    /// World-space velocity.
    pub velocity: V,
    /// Seconds since the particle was born.
    pub age: f32,
    /// Seconds the particle lives; it dies once `age >= lifetime`.
    pub lifetime: f32,
    /// Linear RGBA color.
    pub color: Vector4,
    /// Size.
    pub size: f32,
    /// Orientation: a unit quaternion in 3D, an angle in radians
    /// (counterclockwise) in 2D. The effect's authored angles turn a 3D
    /// particle about its `+Y`, which rolls a billboard and yaws a mesh.
    pub rotation: R,
    /// Angular velocity in radians per second: about each axis of the
    /// particle's own frame in 3D, counterclockwise in 2D.
    pub angular_velocity: S,
    /// Data a script gives the particle. The simulation never changes it;
    /// draws and scripts read it.
    pub custom_data: Vector4,
}

impl<V, R: Default, S: Default> Particle<V, R, S> {
    /// A newborn particle at `position` moving at `velocity` for `lifetime`
    /// seconds: white, size one, unrotated, without custom data.
    pub fn new(position: V, velocity: V, lifetime: f32) -> Self {
        Self {
            position,
            velocity,
            age: 0.0,
            lifetime,
            color: Vector4::ONE,
            size: 1.0,
            rotation: R::default(),
            angular_velocity: S::default(),
            custom_data: Vector4::ZERO,
        }
    }

    /// This particle with `age` set.
    #[must_use]
    pub fn with_age(mut self, age: f32) -> Self {
        self.age = age;
        self
    }

    /// This particle with `color` set.
    #[must_use]
    pub fn with_color(mut self, color: Vector4) -> Self {
        self.color = color;
        self
    }

    /// This particle with `size` set.
    #[must_use]
    pub fn with_size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// This particle with `rotation` set.
    #[must_use]
    pub fn with_rotation(mut self, rotation: R) -> Self {
        self.rotation = rotation;
        self
    }

    /// This particle with `angular_velocity` set.
    #[must_use]
    pub fn with_angular_velocity(mut self, angular_velocity: S) -> Self {
        self.angular_velocity = angular_velocity;
        self
    }

    /// This particle with `custom_data` set.
    #[must_use]
    pub fn with_custom_data(mut self, custom_data: Vector4) -> Self {
        self.custom_data = custom_data;
        self
    }
}

/// Whether `particle` is one a system can hold.
pub(crate) fn particle_is_valid<V: ParticleVec>(particle: &ParticleOf<V>) -> bool {
    let finite = |lanes: &[f32]| lanes.iter().all(|lane| lane.is_finite());
    particle.position.to_vec3().is_finite()
        && particle.velocity.to_vec3().is_finite()
        && particle.color.is_finite()
        && particle.custom_data.is_finite()
        && finite(&V::rotation_lanes(particle.rotation))
        && finite(&V::spin_lanes(particle.angular_velocity))
        && [particle.age, particle.lifetime, particle.size]
            .iter()
            .all(|value| value.is_finite() && *value >= 0.0)
}

/// The particle record of a system whose positions are `V`.
pub(crate) type ParticleOf<V> = Particle<V, <V as ParticleVec>::Rotation, <V as ParticleVec>::Spin>;

impl<V: SimVec, E: ParticleEvents> EmitterCore<V, E> {
    /// The live particles in world space, converted one at a time.
    pub(crate) fn live_particles(&self) -> impl ExactSizeIterator<Item = ParticleOf<V>> + '_ {
        let buffer = &self.particles;
        let colors = buffer.colors();
        let sizes = buffer.sizes();
        let rotations = buffer.rotations();
        let spins = buffer.angular_velocities();
        let custom_data = buffer.custom_data();
        (0..buffer.count() as usize).map(move |i| Particle {
            position: self.position_to_world(buffer.positions()[i]),
            velocity: self.vector_to_world(buffer.velocities()[i]),
            age: buffer.ages()[i],
            lifetime: buffer.lifetimes()[i],
            color: colors.map_or(buffer.start_colors()[i], |lane| lane[i]),
            size: sizes.map_or(buffer.start_sizes()[i], |lane| lane[i]),
            rotation: rotations.map_or(buffer.start_rotations()[i], |lane| lane[i]),
            angular_velocity: spins.map_or(V::Spin::default(), |lane| lane[i]),
            custom_data: custom_data.map_or(Vector4::ZERO, |lane| lane[i]),
        })
    }

    /// Replace the live particles with the first `capacity` that `particles`
    /// yields (world space), decoded straight into the buffer. The `i`-th
    /// written particle takes slot `i` and, when that slot was alive, its
    /// random seed, so its per-particle draws do not change; slots past the
    /// old live count draw fresh seeds. Returns how many were written: at
    /// most `capacity` and [`MAX_PARTICLE_CAPACITY`].
    pub(crate) fn set_particles<I>(&mut self, particles: I, seed: u32, capacity: u32) -> u32
    where
        I: IntoIterator<Item = ParticleOf<V>>,
        I::IntoIter: ExactSizeIterator,
    {
        let particles = particles.into_iter();
        let wanted = particles.len().min(capacity.min(MAX_PARTICLE_CAPACITY) as usize);
        self.particles.reserve_total(wanted as u32);
        let alive = self.particles.count() as usize;
        self.particles.clear();
        for (slot, particle) in particles.take(wanted).enumerate() {
            let seed = if slot < alive {
                self.particles.slot_seed(slot)
            } else {
                let index = self.playback.spawned;
                self.playback.spawned = index.wrapping_add(1);
                particle_seed(seed, index)
            };
            let init = ParticleInit {
                position: self.position_from_world(particle.position),
                velocity: self.vector_from_world(particle.velocity),
                lifetime: particle.lifetime,
                seed,
                color: particle.color,
                size: particle.size,
                rotation: V::finite_rotation(particle.rotation),
                angular_velocity: V::finite_spin(particle.angular_velocity),
                custom_data: particle.custom_data,
            };
            if let Some(index) = self.particles.push_particle(init) {
                self.particles.ages_mut()[index as usize] = particle.age;
            }
        }
        self.particles.count()
    }
}
