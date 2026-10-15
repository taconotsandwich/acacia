// ---------------------------------------------------------------------------
// Per-particle read and write (CPU backend)
// ---------------------------------------------------------------------------

/// One particle's state, as [`read_particles`](ParticleSystem3D::read_particles)
/// reports it and [`write_particles`](ParticleSystem3D::write_particles) takes
/// it. Positions and velocities are in world space.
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

/// A [`Particle`] of a [`ParticleSystem3D`].
#[cfg(feature = "particles3d")]
pub type Particle3D = Particle<Vec3>;
/// A [`Particle`] of a [`ParticleSystem2D`].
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

/// Why particles could not be read or written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ParticleAccessError {
    /// The emitter simulates on the GPU, whose particles stay on the GPU.
    GpuBackend,
}

impl std::fmt::Display for ParticleAccessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GpuBackend => {
                f.write_str("the emitter simulates on the GPU; its particles cannot be accessed")
            }
        }
    }
}

impl std::error::Error for ParticleAccessError {}

impl<V: SimVec> EmitterCore<V> {
    /// Append every live particle, in world space, to `out`.
    pub(crate) fn read_particles(&self, out: &mut Vec<Particle<V>>) {
        let buffer = &self.particles;
        let count = buffer.count() as usize;
        out.reserve(count);
        let colors = buffer.colors();
        let sizes = buffer.sizes();
        let rotations = buffer.rotations();
        let spins = buffer.angular_velocities();
        for i in 0..count {
            out.push(Particle {
                position: self.position_to_world(buffer.positions()[i]),
                velocity: self.vector_to_world(buffer.velocities()[i]),
                age: buffer.ages()[i],
                lifetime: buffer.lifetimes()[i],
                color: colors.map_or(buffer.start_colors()[i], |lane| lane[i]),
                size: sizes.map_or(buffer.start_sizes()[i], |lane| lane[i]),
                rotation: rotations.map_or(buffer.start_rotations()[i], |lane| lane[i]),
                angular_velocity: spins.map_or(0.0, |lane| lane[i]),
            });
        }
    }

    /// Replace the live particles with `particles` (world space), keeping
    /// the random seed of every slot that stays alive so its per-particle
    /// draws do not change. Returns how many were written: at most
    /// [`MAX_PARTICLE_CAPACITY`].
    pub(crate) fn write_particles(&mut self, particles: &[Particle<V>], seed: u32) -> u32 {
        let wanted = particles.len().min(MAX_PARTICLE_CAPACITY as usize) as u32;
        self.particles.reserve_total(wanted);
        let keep = self.particles.count().min(wanted) as usize;
        let mut seeds = self.particles.seeds()[..keep].to_vec();
        while seeds.len() < wanted as usize {
            let index = self.playback.spawned;
            self.playback.spawned = index.wrapping_add(1);
            seeds.push(particle_seed(seed, index));
        }
        self.particles.clear();
        for (particle, seed) in particles.iter().zip(seeds) {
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
