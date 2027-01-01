//! Structure-of-arrays particle storage.

use acacia_core::Vector4;

mod trail;
mod vector;

pub(crate) use trail::TrailTick;
pub use vector::ParticleVec;

/// Upper bound on a single CPU particle buffer's capacity.
///
/// Untrusted asset data cannot request an unbounded CPU allocation.
pub(crate) const MAX_PARTICLE_CAPACITY: u32 = 1 << 20; // 1_048_576

/// Recent positions retained per particle for ribbon (trail) rendering.
///
/// The ribbon's length in time is authored (`TrailConfig::lifetime`); this is
/// how many samples span it. Eight samples give a smooth ribbon and cost
/// `8 * size_of::<V>()` bytes per particle, allocated only for emitters that
/// actually render trails.
pub const TRAIL_SAMPLES: usize = 8;

/// Contiguous SoA storage for a single emitter's particles.
///
/// Required fields (`position`, `velocity`, `age`, `lifetime`) are always
/// allocated to `capacity`. Optional fields stay `None` until enabled, after
/// which they are allocated to `capacity` and never deallocated. All iteration
/// is bounded by `count`, so stale data in slots `>= count` is harmless.
#[derive(Debug, Clone, Default)]
pub struct ParticleBuffer<V: ParticleVec> {
    // Required fields (always allocated).
    position: Vec<V>,
    velocity: Vec<V>,
    age: Vec<f32>,
    lifetime: Vec<f32>,
    /// Each particle's random seed: every per-particle draw after birth (a
    /// modifier's range, a random color) is keyed by it.
    seed: Vec<u32>,
    /// The values the particle was born with. Size and color modifiers
    /// multiply these, rotation modifiers turn them further.
    start_color: Vec<Vector4>,
    start_size: Vec<f32>,
    start_rotation: Vec<V::Rotation>,

    // Optional fields (allocated only if enabled).
    color: Option<Vec<Vector4>>,
    size: Option<Vec<f32>>,
    rotation: Option<Vec<V::Rotation>>,
    angular_velocity: Option<Vec<V::Spin>>,
    /// The texture-sheet cell each particle shows.
    frame: Option<Vec<f32>>,
    /// Data a script gives each particle; the simulation never changes it.
    custom_data: Option<Vec<Vector4>>,
    /// Newest-first ring of the last [`TRAIL_SAMPLES`] positions per particle.
    /// Lives here rather than in a render-side side table because
    /// [`Self::swap_remove`] reorders slots: an index-keyed history kept
    /// anywhere else would smear one dead particle's ribbon onto another.
    trail: Option<Vec<[V; TRAIL_SAMPLES]>>,
    /// Seconds simulated since the trail history last shifted.
    trail_clock: f32,

    // Bookkeeping.
    count: u32,
    capacity: u32,
}

impl<V: ParticleVec> ParticleBuffer<V> {
    /// Create a buffer that can hold up to `capacity` particles.
    ///
    /// The required arrays are pre-allocated to `capacity` length. Optional
    /// fields are not allocated until their `enable_*` method is called.
    ///
    /// `capacity` is clamped to [`MAX_PARTICLE_CAPACITY`] so an untrusted
    /// `max_particles` near `u32::MAX` (from deserialized asset data) cannot
    /// trigger a multi-gigabyte allocation. In-range values are unchanged, and
    /// spawns stay bounded by the resulting capacity (`push` checks `is_full`).
    pub fn with_capacity(capacity: u32) -> Self {
        let capacity = capacity.min(MAX_PARTICLE_CAPACITY);
        let cap = capacity as usize;
        Self {
            position: vec![V::zero(); cap],
            velocity: vec![V::zero(); cap],
            age: vec![0.0; cap],
            lifetime: vec![0.0; cap],
            seed: vec![0; cap],
            start_color: vec![Vector4::ONE; cap],
            start_size: vec![1.0; cap],
            start_rotation: vec![V::Rotation::default(); cap],
            color: None,
            size: None,
            rotation: None,
            angular_velocity: None,
            frame: None,
            custom_data: None,
            trail: None,
            trail_clock: 0.0,
            count: 0,
            capacity,
        }
    }

    /// Number of live particles.
    #[inline]
    pub fn count(&self) -> u32 {
        self.count
    }

    /// Maximum number of particles this buffer can hold.
    #[inline]
    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    /// Returns `true` if there are no live particles.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Returns `true` if the buffer is at capacity.
    #[inline]
    pub fn is_full(&self) -> bool {
        self.count == self.capacity
    }

    /// Allocate the `color` array (linear RGBA), defaulting to opaque white.
    ///
    /// Idempotent: a no-op if already enabled.
    pub fn enable_color(&mut self) {
        if self.color.is_none() {
            let mut lane = vec![Vector4::ONE; self.capacity as usize];
            lane[..self.count as usize].copy_from_slice(self.start_colors());
            self.color = Some(lane);
        }
    }

    /// Allocate the `size` array, defaulting to `1.0`. Idempotent.
    pub fn enable_size(&mut self) {
        if self.size.is_none() {
            let mut lane = vec![1.0; self.capacity as usize];
            lane[..self.count as usize].copy_from_slice(self.start_sizes());
            self.size = Some(lane);
        }
    }

    /// Allocate the `rotation` array, defaulting to no rotation. Idempotent.
    pub fn enable_rotation(&mut self) {
        if self.rotation.is_none() {
            let mut lane = vec![V::Rotation::default(); self.capacity as usize];
            lane[..self.count as usize].copy_from_slice(self.start_rotations());
            self.rotation = Some(lane);
        }
    }

    /// Allocate the `angular_velocity` array, defaulting to no spin.
    /// Idempotent.
    pub fn enable_angular_velocity(&mut self) {
        if self.angular_velocity.is_none() {
            self.angular_velocity = Some(vec![V::Spin::default(); self.capacity as usize]);
        }
    }

    /// Allocate the texture-sheet `frame` array, defaulting to the first
    /// cell. Idempotent.
    pub fn enable_frame(&mut self) {
        if self.frame.is_none() {
            self.frame = Some(vec![0.0; self.capacity as usize]);
        }
    }

    /// Allocate the `custom_data` array, defaulting to zeros. Idempotent.
    pub fn enable_custom_data(&mut self) {
        if self.custom_data.is_none() {
            self.custom_data = Some(vec![Vector4::ZERO; self.capacity as usize]);
        }
    }

    /// Allocate the per-particle trail history.
    ///
    /// Every live particle's samples are seeded with its *current* position, so
    /// a ribbon switched on mid-flight starts as a point at the particle rather
    /// than a streak reaching back to the world origin. Idempotent.
    pub fn enable_trail(&mut self) {
        if self.trail.is_some() {
            return;
        }
        let mut trail = vec![[V::zero(); TRAIL_SAMPLES]; self.capacity as usize];
        for (samples, position) in trail.iter_mut().zip(&self.position[..self.count as usize]) {
            *samples = [*position; TRAIL_SAMPLES];
        }
        self.trail = Some(trail);
        self.trail_clock = 0.0;
    }

    /// Advance every live particle's trail history by `dt` seconds. A no-op
    /// when trails are disabled.
    ///
    /// Sample `0` always follows the particle's current position. The older
    /// samples are taken every `interval` seconds of simulated time: sample
    /// `k` is where the particle was at the `k`-th most recent multiple of
    /// `interval`, so a ribbon spans the same time, and passes through the
    /// same points, at any frame rate. A step long enough to owe several
    /// samples places them along the straight line it moved. A non-positive
    /// or non-finite `interval` shifts once per call, keeping the previous
    /// head as sample `1`.
    ///
    /// Called once per simulation step, after integration, so sample `0` is
    /// always the position the particle is drawn at this frame.
    pub fn record_trail(&mut self, dt: f32, interval: f32) {
        let Some(trail) = self.trail.as_mut() else {
            return;
        };
        let TrailTick {
            dt,
            shift,
            residual,
            timed,
        } = TrailTick::advance(&mut self.trail_clock, dt, interval);
        let shift = shift as usize;
        for (samples, position) in trail.iter_mut().zip(&self.position[..self.count as usize]) {
            let previous = samples[0];
            if shift > 0 {
                samples.copy_within(1..TRAIL_SAMPLES - shift, 1 + shift);
                for (j, sample) in samples[1..=shift].iter_mut().enumerate() {
                    // Where along this step's path the sample fell: 0 at the
                    // previous position, 1 at the current one.
                    let along = if !timed {
                        0.0
                    } else if dt > 0.0 {
                        (1.0 - (residual + j as f32 * interval) / dt).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    *sample = previous * (1.0 - along) + *position * along;
                }
            }
            samples[0] = *position;
        }
    }

    /// Append a particle with `age = 0.0` and default start values.
    ///
    /// Any enabled optional field is reset to its default in the new slot.
    /// Returns the index of the new particle, or `None` if the buffer is full.
    #[cfg(test)]
    pub fn push(&mut self, position: V, velocity: V, lifetime: f32) -> Option<u32> {
        self.push_particle(ParticleInit::new(position, velocity, lifetime))
    }

    /// Append a fully described particle with `age = 0.0`.
    ///
    /// Enabled color, size, rotation and angular-velocity fields start at the
    /// particle's start values. A particle given a spin or custom data
    /// enables the fields that keep them. Returns the index of the new
    /// particle, or `None` if the buffer is full.
    pub(crate) fn push_particle(&mut self, init: ParticleInit<V>) -> Option<u32> {
        if self.is_full() {
            return None;
        }
        if init.angular_velocity != V::Spin::default() {
            self.enable_rotation();
            self.enable_angular_velocity();
        }
        if init.custom_data != Vector4::ZERO {
            self.enable_custom_data();
        }
        let i = self.count as usize;
        let position = init.position;
        self.position[i] = position;
        self.velocity[i] = init.velocity;
        self.age[i] = 0.0;
        self.lifetime[i] = init.lifetime;
        self.seed[i] = init.seed;
        self.start_color[i] = init.color;
        self.start_size[i] = init.size;
        self.start_rotation[i] = init.rotation;

        if let Some(color) = self.color.as_mut() {
            color[i] = init.color;
        }
        if let Some(size) = self.size.as_mut() {
            size[i] = init.size;
        }
        if let Some(rotation) = self.rotation.as_mut() {
            rotation[i] = init.rotation;
        }
        if let Some(angular_velocity) = self.angular_velocity.as_mut() {
            angular_velocity[i] = init.angular_velocity;
        }
        if let Some(frame) = self.frame.as_mut() {
            frame[i] = 0.0;
        }
        if let Some(custom_data) = self.custom_data.as_mut() {
            custom_data[i] = init.custom_data;
        }
        if let Some(trail) = self.trail.as_mut() {
            // A new particle's whole history is its spawn point: its ribbon
            // grows out of the spawn position instead of snapping in from
            // whatever the recycled slot held.
            trail[i] = [position; TRAIL_SAMPLES];
        }

        self.count += 1;
        Some(i as u32)
    }

    /// Remove the particle at `index` in O(1) by moving the last live particle
    /// into its slot, then decrementing `count`.
    ///
    /// Keeps the live range `[0, count)` hole-free across every allocated
    /// array. If `index` is already the last live particle, this just
    /// decrements `count`.
    ///
    /// # Panics
    ///
    /// Panics if `index >= count`.
    pub fn swap_remove(&mut self, index: u32) {
        assert!(
            index < self.count,
            "swap_remove: index {index} out of bounds for count {}",
            self.count
        );
        let i = index as usize;
        let last = (self.count - 1) as usize;
        if i != last {
            self.position[i] = self.position[last];
            self.velocity[i] = self.velocity[last];
            self.age[i] = self.age[last];
            self.lifetime[i] = self.lifetime[last];
            self.seed[i] = self.seed[last];
            self.start_color[i] = self.start_color[last];
            self.start_size[i] = self.start_size[last];
            self.start_rotation[i] = self.start_rotation[last];

            if let Some(color) = self.color.as_mut() {
                color[i] = color[last];
            }
            if let Some(size) = self.size.as_mut() {
                size[i] = size[last];
            }
            if let Some(rotation) = self.rotation.as_mut() {
                rotation[i] = rotation[last];
            }
            if let Some(angular_velocity) = self.angular_velocity.as_mut() {
                angular_velocity[i] = angular_velocity[last];
            }
            if let Some(frame) = self.frame.as_mut() {
                frame[i] = frame[last];
            }
            if let Some(custom_data) = self.custom_data.as_mut() {
                custom_data[i] = custom_data[last];
            }
            if let Some(trail) = self.trail.as_mut() {
                trail[i] = trail[last];
            }
        }
        self.count -= 1;
    }

    /// Drop all live particles without deallocating the backing arrays.
    pub fn clear(&mut self) {
        self.count = 0;
        self.trail_clock = 0.0;
    }

    /// The seed slot `index` holds, live or not: clearing keeps each slot's
    /// seed until the slot is written again.
    #[inline]
    pub(crate) fn slot_seed(&self, index: usize) -> u32 {
        self.seed[index]
    }

    /// Live particle positions.
    #[inline]
    pub fn positions(&self) -> &[V] {
        &self.position[..self.count as usize]
    }

    /// Mutable live particle positions.
    #[inline]
    #[cfg(test)]
    pub fn positions_mut(&mut self) -> &mut [V] {
        &mut self.position[..self.count as usize]
    }

    /// Live particle velocities.
    #[inline]
    pub fn velocities(&self) -> &[V] {
        &self.velocity[..self.count as usize]
    }

    /// Live particle ages.
    #[inline]
    pub fn ages(&self) -> &[f32] {
        &self.age[..self.count as usize]
    }

    /// Mutable live particle ages.
    #[inline]
    pub fn ages_mut(&mut self) -> &mut [f32] {
        &mut self.age[..self.count as usize]
    }

    /// Live particle lifetimes.
    #[inline]
    pub fn lifetimes(&self) -> &[f32] {
        &self.lifetime[..self.count as usize]
    }

    /// Live particle colors, if the `color` field is enabled.
    #[inline]
    pub fn colors(&self) -> Option<&[Vector4]> {
        self.color.as_deref().map(|c| &c[..self.count as usize])
    }

    /// Live particle sizes, if the `size` field is enabled.
    #[inline]
    pub fn sizes(&self) -> Option<&[f32]> {
        self.size.as_deref().map(|s| &s[..self.count as usize])
    }

    /// Live particle rotations, if the `rotation` field is enabled.
    #[inline]
    pub fn rotations(&self) -> Option<&[V::Rotation]> {
        self.rotation.as_deref().map(|r| &r[..self.count as usize])
    }

    /// Live particle angular velocities, if the field is enabled.
    #[inline]
    pub fn angular_velocities(&self) -> Option<&[V::Spin]> {
        self.angular_velocity.as_deref().map(|a| &a[..self.count as usize])
    }

    /// Live particle custom data, if the `custom_data` field is enabled.
    #[inline]
    pub fn custom_data(&self) -> Option<&[Vector4]> {
        self.custom_data.as_deref().map(|d| &d[..self.count as usize])
    }

    /// Live particle texture-sheet cells, if the `frame` field is enabled.
    #[inline]
    pub fn frames(&self) -> Option<&[f32]> {
        self.frame.as_deref().map(|f| &f[..self.count as usize])
    }

    /// Mutable live particle texture-sheet cells, if the field is enabled.
    #[inline]
    #[cfg(test)]
    pub fn frames_mut(&mut self) -> Option<&mut [f32]> {
        let count = self.count as usize;
        self.frame.as_deref_mut().map(|f| &mut f[..count])
    }

    /// Live particles' trail history (newest sample first), if enabled.
    #[inline]
    pub fn trails(&self) -> Option<&[[V; TRAIL_SAMPLES]]> {
        self.trail.as_deref().map(|t| &t[..self.count as usize])
    }

    /// Live particle seeds.
    #[inline]
    pub fn seeds(&self) -> &[u32] {
        &self.seed[..self.count as usize]
    }

    /// Live particles' start colors.
    #[inline]
    pub fn start_colors(&self) -> &[Vector4] {
        &self.start_color[..self.count as usize]
    }

    /// Live particles' start sizes.
    #[inline]
    pub fn start_sizes(&self) -> &[f32] {
        &self.start_size[..self.count as usize]
    }

    /// Live particles' start rotations.
    #[inline]
    pub fn start_rotations(&self) -> &[V::Rotation] {
        &self.start_rotation[..self.count as usize]
    }

    /// Grow the buffer so it holds at least `capacity` particles (clamped to
    /// [`MAX_PARTICLE_CAPACITY`]), keeping the live ones and every enabled
    /// field.
    pub(crate) fn reserve_total(&mut self, capacity: u32) {
        let capacity = capacity.min(MAX_PARTICLE_CAPACITY);
        if capacity <= self.capacity {
            return;
        }
        let n = capacity as usize;
        self.position.resize(n, V::zero());
        self.velocity.resize(n, V::zero());
        self.age.resize(n, 0.0);
        self.lifetime.resize(n, 0.0);
        self.seed.resize(n, 0);
        self.start_color.resize(n, Vector4::ONE);
        self.start_size.resize(n, 1.0);
        self.start_rotation.resize(n, V::Rotation::default());
        if let Some(lane) = self.color.as_mut() {
            lane.resize(n, Vector4::ONE);
        }
        if let Some(lane) = self.size.as_mut() {
            lane.resize(n, 1.0);
        }
        if let Some(lane) = self.rotation.as_mut() {
            lane.resize(n, V::Rotation::default());
        }
        if let Some(lane) = self.angular_velocity.as_mut() {
            lane.resize(n, V::Spin::default());
        }
        if let Some(lane) = self.frame.as_mut() {
            lane.resize(n, 0.0);
        }
        if let Some(lane) = self.custom_data.as_mut() {
            lane.resize(n, Vector4::ZERO);
        }
        if let Some(lane) = self.trail.as_mut() {
            lane.resize(n, [V::zero(); TRAIL_SAMPLES]);
        }
        self.capacity = capacity;
    }

    /// Enable every optional field `layout` asks for. Fields already enabled
    /// stay enabled.
    pub(crate) fn apply_layout(&mut self, layout: &crate::compiled::BufferLayout) {
        if layout.color {
            self.enable_color();
        }
        if layout.size {
            self.enable_size();
        }
        if layout.rotation {
            self.enable_rotation();
        }
        if layout.angular_velocity {
            self.enable_angular_velocity();
        }
        if layout.frame {
            self.enable_frame();
        }
        if layout.trail {
            self.enable_trail();
        }
    }
}

/// Every live-range array of a buffer, borrowed at once so a loop can read
/// some lanes while writing others.
pub(crate) struct ParticleLanes<'a, V: ParticleVec> {
    pub position: &'a mut [V],
    pub velocity: &'a mut [V],
    pub age: &'a mut [f32],
    pub lifetime: &'a [f32],
    pub seed: &'a [u32],
    pub start_color: &'a [Vector4],
    pub start_size: &'a [f32],
    pub start_rotation: &'a [V::Rotation],
    pub color: Option<&'a mut [Vector4]>,
    pub size: Option<&'a mut [f32]>,
    pub rotation: Option<&'a mut [V::Rotation]>,
    pub angular_velocity: Option<&'a [V::Spin]>,
    pub frame: Option<&'a mut [f32]>,
}

impl<V: ParticleVec> ParticleBuffer<V> {
    /// Borrow every live-range array at once.
    pub(crate) fn lanes(&mut self) -> ParticleLanes<'_, V> {
        let n = self.count as usize;
        ParticleLanes {
            position: &mut self.position[..n],
            velocity: &mut self.velocity[..n],
            age: &mut self.age[..n],
            lifetime: &self.lifetime[..n],
            seed: &self.seed[..n],
            start_color: &self.start_color[..n],
            start_size: &self.start_size[..n],
            start_rotation: &self.start_rotation[..n],
            color: self.color.as_deref_mut().map(|lane| &mut lane[..n]),
            size: self.size.as_deref_mut().map(|lane| &mut lane[..n]),
            rotation: self.rotation.as_deref_mut().map(|lane| &mut lane[..n]),
            angular_velocity: self.angular_velocity.as_deref().map(|lane| &lane[..n]),
            frame: self.frame.as_deref_mut().map(|lane| &mut lane[..n]),
        }
    }
}

/// Everything a new particle starts with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ParticleInit<V: ParticleVec> {
    pub position: V,
    pub velocity: V,
    pub lifetime: f32,
    pub seed: u32,
    pub color: Vector4,
    pub size: f32,
    pub rotation: V::Rotation,
    pub angular_velocity: V::Spin,
    pub custom_data: Vector4,
}

impl<V: ParticleVec> ParticleInit<V> {
    /// A particle with the default start values (white, size one, unrotated).
    #[cfg(test)]
    pub(crate) fn new(position: V, velocity: V, lifetime: f32) -> Self {
        Self {
            position,
            velocity,
            lifetime,
            seed: 0,
            color: Vector4::ONE,
            size: 1.0,
            rotation: V::Rotation::default(),
            angular_velocity: V::Spin::default(),
            custom_data: Vector4::ZERO,
        }
    }
}

#[cfg(test)]
#[path = "tests/buffer/mod.rs"]
mod tests;
