// ---------------------------------------------------------------------------
// Per-particle read and write (CPU backend)
// ---------------------------------------------------------------------------

/// One particle's state, as [`read_particles`](CpuParticleSystem3D::read_particles)
/// reports it and [`write_particles`](CpuParticleSystem3D::write_particles)
/// takes it. Positions and velocities are in world space.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Particle<V> {
    /// World-space position.
    pub position: V,
    /// World-space velocity.
    pub velocity: V,
    /// Seconds since the particle was born.
    pub age: f32,
    /// Seconds the particle lives; it dies once `age >= lifetime`.
    pub lifetime: f32,
    /// Linear RGBA color.
    pub color: Vec4,
    /// Size.
    pub size: f32,
    /// Rotation in radians.
    pub rotation: f32,
    /// Angular velocity in radians per second.
    pub angular_velocity: f32,
}

/// A [`Particle`] of a 3D particle system.
#[cfg(feature = "particles3d")]
pub type Particle3D = Particle<Vec3>;
/// A [`Particle`] of a 2D particle system.
#[cfg(feature = "particles2d")]
pub type Particle2D = Particle<Vec2>;

impl<V> Particle<V> {
    /// A newborn particle at `position` moving at `velocity` for `lifetime`
    /// seconds: white, size one, unrotated.
    pub fn new(position: V, velocity: V, lifetime: f32) -> Self {
        Self {
            position,
            velocity,
            age: 0.0,
            lifetime,
            color: Vec4::ONE,
            size: 1.0,
            rotation: 0.0,
            angular_velocity: 0.0,
        }
    }
}

impl<V: SimVec> EmitterCore<V> {
    /// The live particles in world space, converted one at a time.
    pub(crate) fn live_particles(&self) -> impl ExactSizeIterator<Item = Particle<V>> + '_ {
        let buffer = &self.particles;
        let colors = buffer.colors();
        let sizes = buffer.sizes();
        let rotations = buffer.rotations();
        let spins = buffer.angular_velocities();
        (0..buffer.count() as usize).map(move |i| Particle {
            position: self.position_to_world(buffer.positions()[i]),
            velocity: self.vector_to_world(buffer.velocities()[i]),
            age: buffer.ages()[i],
            lifetime: buffer.lifetimes()[i],
            color: colors.map_or(buffer.start_colors()[i], |lane| lane[i]),
            size: sizes.map_or(buffer.start_sizes()[i], |lane| lane[i]),
            rotation: rotations.map_or(buffer.start_rotations()[i], |lane| lane[i]),
            angular_velocity: spins.map_or(0.0, |lane| lane[i]),
        })
    }

    /// Replace the live particles with the first `capacity` that `particles`
    /// yields (world space), decoded straight into the buffer. The `i`-th
    /// written particle takes slot `i` and, when that slot was alive, its
    /// random seed, so its per-particle draws do not change; slots past the
    /// old live count draw fresh seeds. Returns how many were written: at
    /// most `capacity` and [`MAX_PARTICLE_CAPACITY`].
    pub(crate) fn write_particles<I>(&mut self, particles: I, seed: u32, capacity: u32) -> u32
    where
        I: IntoIterator<Item = Particle<V>>,
        I::IntoIter: ExactSizeIterator,
    {
        let particles = particles.into_iter();
        let wanted = particles
            .len()
            .min(capacity.min(MAX_PARTICLE_CAPACITY) as usize);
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
                rotation: particle.rotation,
                angular_velocity: particle.angular_velocity,
            };
            if let Some(index) = self.particles.push_particle(init) {
                self.particles.ages_mut()[index as usize] = particle.age;
            }
        }
        self.particles.count()
    }
}
