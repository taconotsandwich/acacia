//! Structure-of-arrays (SoA) particle storage.
//!
//! A [`ParticleBuffer`] holds all live particles for a single emitter in
//! separate, cache-friendly arrays. Dead particles are removed via O(1)
//! swap-remove, which keeps the live range `[0, count)` hole-free at the cost
//! of not preserving particle order (sorting for rendering happens elsewhere).

use std::ops::{Add, Mul};

use glam::{Vec2, Vec3, Vec4};

/// Vector type usable as a particle position/velocity.
///
/// Implemented for both [`glam::Vec3`] (3D emitters) and [`glam::Vec2`] (2D
/// emitters) so that spawn, modifier, and kill logic can be written once and
/// monomorphized per dimension.
pub trait ParticleVec: Copy + Default + Add<Output = Self> + Mul<f32, Output = Self> {
    /// The additive identity (zero vector).
    fn zero() -> Self;
    /// The Euclidean length (magnitude) of the vector.
    fn length(self) -> f32;
    /// The unit vector in the same direction, or the zero vector if the length
    /// is approximately zero (avoids producing `NaN`).
    fn normalize_or_zero(self) -> Self;

    /// Construct a vector with every component set to `value` (broadcast).
    ///
    /// Used to add a scalar (e.g. a time-scroll offset) uniformly to every
    /// component of a sample point.
    fn splat(value: f32) -> Self;

    /// Project a [`Vec3`] down to this dimension.
    ///
    /// This is the bridge used by the serializable [`crate::effect::ModifierDesc`]
    /// (which always stores vector-valued fields as `Vec3`) to build a runtime
    /// [`crate::modifier::Modifier<V>`] for either dimension. For `Vec3` this is
    /// the identity; for `Vec2` it keeps the `xy` components and drops `z`.
    fn from_vec3(value: Vec3) -> Self;

    /// Widen this vector back to a [`Vec3`].
    ///
    /// The inverse direction of [`from_vec3`](ParticleVec::from_vec3): `Vec3`
    /// is the identity, and `Vec2` extends with `z = 0`.
    fn to_vec3(self) -> Vec3;

    /// A divergence-free ("curl") noise vector sampled at `sample_point`.
    ///
    /// Used by the `Noise` particle modifier to push particles along smooth,
    /// swirling, volume-preserving flow fields. The result is the curl of an
    /// underlying smooth potential field, summed over `octaves` of value noise
    /// at doubling frequency and halving amplitude (octaves are clamped to at
    /// least one).
    ///
    /// The construction is dimension-specific: in 2D the curl of a scalar
    /// potential `psi` is `(d psi / d y, -d psi / d x)`; in 3D it is the curl
    /// of a 3-component vector potential computed by central finite
    /// differences. Both implementations are deterministic (hash-based, no
    /// external state) and are guaranteed to return a finite vector (never
    /// `NaN` or infinity).
    fn curl_noise(sample_point: Self, octaves: u32) -> Self;
}

impl ParticleVec for Vec3 {
    #[inline]
    fn zero() -> Self {
        Vec3::ZERO
    }

    #[inline]
    fn length(self) -> f32 {
        Vec3::length(self)
    }

    #[inline]
    fn normalize_or_zero(self) -> Self {
        Vec3::normalize_or_zero(self)
    }

    #[inline]
    fn splat(value: f32) -> Self {
        Vec3::splat(value)
    }

    #[inline]
    fn from_vec3(value: Vec3) -> Self {
        value
    }

    #[inline]
    fn to_vec3(self) -> Vec3 {
        self
    }

    fn curl_noise(sample_point: Self, octaves: u32) -> Self {
        // Curl of a 3-component vector potential P = (p0, p1, p2):
        //   curl P = (dp2/dy - dp1/dz, dp0/dz - dp2/dx, dp1/dx - dp0/dy)
        // Each potential component is an independent fractal value-noise field
        // (offset by a large constant so the three fields decorrelate). The
        // partial derivatives are estimated with central differences.
        const EPS: f32 = 1.0e-3;
        // Offsets that move each potential component into a different region of
        // the noise field, keeping the three components independent.
        const OFF1: Vec3 = Vec3::new(31.41, 27.18, 16.18);
        const OFF2: Vec3 = Vec3::new(58.20, 99.13, 41.42);

        let p = sample_point;
        // Potential component 0 sampled at +/- eps along y and z.
        let p0_y1 = noise::fbm3(p + Vec3::new(0.0, EPS, 0.0), octaves);
        let p0_y0 = noise::fbm3(p - Vec3::new(0.0, EPS, 0.0), octaves);
        let p0_z1 = noise::fbm3(p + Vec3::new(0.0, 0.0, EPS), octaves);
        let p0_z0 = noise::fbm3(p - Vec3::new(0.0, 0.0, EPS), octaves);
        // Potential component 1 (offset region) along x and z.
        let p1_x1 = noise::fbm3(p + Vec3::new(EPS, 0.0, 0.0) + OFF1, octaves);
        let p1_x0 = noise::fbm3(p - Vec3::new(EPS, 0.0, 0.0) + OFF1, octaves);
        let p1_z1 = noise::fbm3(p + Vec3::new(0.0, 0.0, EPS) + OFF1, octaves);
        let p1_z0 = noise::fbm3(p - Vec3::new(0.0, 0.0, EPS) + OFF1, octaves);
        // Potential component 2 (offset region) along x and y.
        let p2_x1 = noise::fbm3(p + Vec3::new(EPS, 0.0, 0.0) + OFF2, octaves);
        let p2_x0 = noise::fbm3(p - Vec3::new(EPS, 0.0, 0.0) + OFF2, octaves);
        let p2_y1 = noise::fbm3(p + Vec3::new(0.0, EPS, 0.0) + OFF2, octaves);
        let p2_y0 = noise::fbm3(p - Vec3::new(0.0, EPS, 0.0) + OFF2, octaves);

        let inv = 1.0 / (2.0 * EPS);
        let dp0_dy = (p0_y1 - p0_y0) * inv;
        let dp0_dz = (p0_z1 - p0_z0) * inv;
        let dp1_dx = (p1_x1 - p1_x0) * inv;
        let dp1_dz = (p1_z1 - p1_z0) * inv;
        let dp2_dx = (p2_x1 - p2_x0) * inv;
        let dp2_dy = (p2_y1 - p2_y0) * inv;

        Vec3::new(dp2_dy - dp1_dz, dp0_dz - dp2_dx, dp1_dx - dp0_dy)
    }
}

impl ParticleVec for Vec2 {
    #[inline]
    fn zero() -> Self {
        Vec2::ZERO
    }

    #[inline]
    fn length(self) -> f32 {
        Vec2::length(self)
    }

    #[inline]
    fn normalize_or_zero(self) -> Self {
        Vec2::normalize_or_zero(self)
    }

    #[inline]
    fn splat(value: f32) -> Self {
        Vec2::splat(value)
    }

    #[inline]
    fn from_vec3(value: Vec3) -> Self {
        value.truncate()
    }

    #[inline]
    fn to_vec3(self) -> Vec3 {
        self.extend(0.0)
    }

    fn curl_noise(sample_point: Self, octaves: u32) -> Self {
        // In 2D the curl of a scalar potential psi(x, y) is the divergence-free
        // field (d psi / d y, -d psi / d x). Estimate both partials with central
        // differences over a fractal value-noise scalar field.
        const EPS: f32 = 1.0e-3;
        let p = sample_point;
        let psi_x1 = noise::fbm2(p + Vec2::new(EPS, 0.0), octaves);
        let psi_x0 = noise::fbm2(p - Vec2::new(EPS, 0.0), octaves);
        let psi_y1 = noise::fbm2(p + Vec2::new(0.0, EPS), octaves);
        let psi_y0 = noise::fbm2(p - Vec2::new(0.0, EPS), octaves);
        let inv = 1.0 / (2.0 * EPS);
        let dpsi_dx = (psi_x1 - psi_x0) * inv;
        let dpsi_dy = (psi_y1 - psi_y0) * inv;
        Vec2::new(dpsi_dy, -dpsi_dx)
    }
}

/// Deterministic, dependency-free value noise used by [`ParticleVec::curl_noise`].
///
/// This is a compact integer-hash value-noise implementation with smooth
/// (quintic) interpolation, summed over octaves to form fractional Brownian
/// motion (fBm). It favours determinism and finiteness over spectral purity:
/// the same input always yields the same output on every platform, and the
/// output is bounded to roughly `[-1, 1]`, so it can never produce `NaN` or
/// infinity.
mod noise {
    use glam::{Vec2, Vec3};

    /// 32-bit integer avalanche hash (a variant of the well-known `wang`/`xxhash`
    /// finalizer). Maps a grid coordinate to a well-mixed `u32`.
    #[inline]
    fn hash_u32(mut x: u32) -> u32 {
        x ^= x >> 16;
        x = x.wrapping_mul(0x7feb_352d);
        x ^= x >> 15;
        x = x.wrapping_mul(0x846c_a68b);
        x ^= x >> 16;
        x
    }

    /// Hash an integer lattice point (2D) to a gradient/value in `[-1, 1]`.
    #[inline]
    fn hash2(ix: i32, iy: i32) -> f32 {
        let h =
            hash_u32((ix as u32).wrapping_mul(0x8da6_b343) ^ (iy as u32).wrapping_mul(0xd8163841));
        // Top 24 bits -> [0, 1) -> [-1, 1).
        let unit = (h >> 8) as f32 * (1.0 / (1u32 << 24) as f32);
        unit * 2.0 - 1.0
    }

    /// Hash an integer lattice point (3D) to a value in `[-1, 1]`.
    #[inline]
    fn hash3(ix: i32, iy: i32, iz: i32) -> f32 {
        let h = hash_u32(
            (ix as u32).wrapping_mul(0x8da6_b343)
                ^ (iy as u32).wrapping_mul(0xd816_3841)
                ^ (iz as u32).wrapping_mul(0xcb1a_b31f),
        );
        let unit = (h >> 8) as f32 * (1.0 / (1u32 << 24) as f32);
        unit * 2.0 - 1.0
    }

    /// Quintic smoothstep `6t^5 - 15t^4 + 10t^3` (Perlin's fade curve), which
    /// has zero first and second derivatives at the endpoints for C2 continuity.
    #[inline]
    fn fade(t: f32) -> f32 {
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }

    #[inline]
    fn lerp(a: f32, b: f32, t: f32) -> f32 {
        a + (b - a) * t
    }

    /// A single octave of 2D value noise in roughly `[-1, 1]`.
    fn value2(p: Vec2) -> f32 {
        let xf = p.x.floor();
        let yf = p.y.floor();
        let ix = xf as i32;
        let iy = yf as i32;
        let fx = p.x - xf;
        let fy = p.y - yf;
        let ux = fade(fx);
        let uy = fade(fy);

        let c00 = hash2(ix, iy);
        let c10 = hash2(ix + 1, iy);
        let c01 = hash2(ix, iy + 1);
        let c11 = hash2(ix + 1, iy + 1);

        let x0 = lerp(c00, c10, ux);
        let x1 = lerp(c01, c11, ux);
        lerp(x0, x1, uy)
    }

    /// A single octave of 3D value noise in roughly `[-1, 1]`.
    fn value3(p: Vec3) -> f32 {
        let xf = p.x.floor();
        let yf = p.y.floor();
        let zf = p.z.floor();
        let ix = xf as i32;
        let iy = yf as i32;
        let iz = zf as i32;
        let fx = p.x - xf;
        let fy = p.y - yf;
        let fz = p.z - zf;
        let ux = fade(fx);
        let uy = fade(fy);
        let uz = fade(fz);

        let c000 = hash3(ix, iy, iz);
        let c100 = hash3(ix + 1, iy, iz);
        let c010 = hash3(ix, iy + 1, iz);
        let c110 = hash3(ix + 1, iy + 1, iz);
        let c001 = hash3(ix, iy, iz + 1);
        let c101 = hash3(ix + 1, iy, iz + 1);
        let c011 = hash3(ix, iy + 1, iz + 1);
        let c111 = hash3(ix + 1, iy + 1, iz + 1);

        let x00 = lerp(c000, c100, ux);
        let x10 = lerp(c010, c110, ux);
        let x01 = lerp(c001, c101, ux);
        let x11 = lerp(c011, c111, ux);
        let y0 = lerp(x00, x10, uy);
        let y1 = lerp(x01, x11, uy);
        lerp(y0, y1, uz)
    }

    /// Clamp `octaves` into a small sane range so the loops always run at least
    /// once and never spin for an absurd count.
    #[inline]
    fn clamp_octaves(octaves: u32) -> u32 {
        octaves.clamp(1, 8)
    }

    /// Fractional Brownian motion (summed octaves) of 2D value noise.
    ///
    /// The sum is normalized by the total amplitude so the result stays in
    /// roughly `[-1, 1]` regardless of octave count.
    pub fn fbm2(p: Vec2, octaves: u32) -> f32 {
        let octaves = clamp_octaves(octaves);
        let mut freq = 1.0_f32;
        let mut amp = 1.0_f32;
        let mut sum = 0.0_f32;
        let mut total = 0.0_f32;
        for _ in 0..octaves {
            sum += value2(p * freq) * amp;
            total += amp;
            freq *= 2.0;
            amp *= 0.5;
        }
        sum / total
    }

    /// Fractional Brownian motion (summed octaves) of 3D value noise.
    pub fn fbm3(p: Vec3, octaves: u32) -> f32 {
        let octaves = clamp_octaves(octaves);
        let mut freq = 1.0_f32;
        let mut amp = 1.0_f32;
        let mut sum = 0.0_f32;
        let mut total = 0.0_f32;
        for _ in 0..octaves {
            sum += value3(p * freq) * amp;
            total += amp;
            freq *= 2.0;
            amp *= 0.5;
        }
        sum / total
    }
}

/// Upper bound on a single CPU particle buffer's capacity.
///
/// `capacity` flows from the emitter/effect `max_particles` field, which is a
/// `#[serde(default)]` on untrusted asset data. A hostile or typo'd value near
/// `u32::MAX` would otherwise request a multi-gigabyte allocation here (the SoA
/// arrays alone are tens of bytes per slot) and OOM-abort the process. One
/// million particles is already far beyond any sane CPU-simulated effect (the
/// default `max_particles` is ~1000), so clamping to `1 << 20` caps the worst
/// case at a few tens of MB while never affecting in-range buffers.
const MAX_PARTICLE_CAPACITY: u32 = 1 << 20; // 1_048_576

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

    // Optional fields (allocated only if enabled).
    color: Option<Vec<Vec4>>,
    size: Option<Vec<f32>>,
    rotation: Option<Vec<f32>>,
    angular_velocity: Option<Vec<f32>>,
    custom_data: Option<Vec<[f32; 4]>>,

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
            color: None,
            size: None,
            rotation: None,
            angular_velocity: None,
            custom_data: None,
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
            self.color = Some(vec![Vec4::ONE; self.capacity as usize]);
        }
    }

    /// Allocate the `size` array, defaulting to `1.0`. Idempotent.
    pub fn enable_size(&mut self) {
        if self.size.is_none() {
            self.size = Some(vec![1.0; self.capacity as usize]);
        }
    }

    /// Allocate the `rotation` array (radians), defaulting to `0.0`. Idempotent.
    pub fn enable_rotation(&mut self) {
        if self.rotation.is_none() {
            self.rotation = Some(vec![0.0; self.capacity as usize]);
        }
    }

    /// Allocate the `angular_velocity` array, defaulting to `0.0`. Idempotent.
    pub fn enable_angular_velocity(&mut self) {
        if self.angular_velocity.is_none() {
            self.angular_velocity = Some(vec![0.0; self.capacity as usize]);
        }
    }

    /// Allocate the `custom_data` array, defaulting to zeros. Idempotent.
    pub fn enable_custom_data(&mut self) {
        if self.custom_data.is_none() {
            self.custom_data = Some(vec![[0.0; 4]; self.capacity as usize]);
        }
    }

    /// Append a particle with `age = 0.0`.
    ///
    /// Any enabled optional field is reset to its default in the new slot.
    /// Returns the index of the new particle, or `None` if the buffer is full.
    pub fn push(&mut self, position: V, velocity: V, lifetime: f32) -> Option<u32> {
        if self.is_full() {
            return None;
        }
        let i = self.count as usize;
        self.position[i] = position;
        self.velocity[i] = velocity;
        self.age[i] = 0.0;
        self.lifetime[i] = lifetime;

        if let Some(color) = self.color.as_mut() {
            color[i] = Vec4::ONE;
        }
        if let Some(size) = self.size.as_mut() {
            size[i] = 1.0;
        }
        if let Some(rotation) = self.rotation.as_mut() {
            rotation[i] = 0.0;
        }
        if let Some(angular_velocity) = self.angular_velocity.as_mut() {
            angular_velocity[i] = 0.0;
        }
        if let Some(custom_data) = self.custom_data.as_mut() {
            custom_data[i] = [0.0; 4];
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
            if let Some(custom_data) = self.custom_data.as_mut() {
                custom_data[i] = custom_data[last];
            }
        }
        self.count -= 1;
    }

    /// Drop all live particles without deallocating the backing arrays.
    pub fn clear(&mut self) {
        self.count = 0;
    }

    /// Live particle positions.
    #[inline]
    pub fn positions(&self) -> &[V] {
        &self.position[..self.count as usize]
    }

    /// Mutable live particle positions.
    #[inline]
    pub fn positions_mut(&mut self) -> &mut [V] {
        &mut self.position[..self.count as usize]
    }

    /// Live particle velocities.
    #[inline]
    pub fn velocities(&self) -> &[V] {
        &self.velocity[..self.count as usize]
    }

    /// Mutable live particle velocities.
    #[inline]
    pub fn velocities_mut(&mut self) -> &mut [V] {
        &mut self.velocity[..self.count as usize]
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

    /// Mutable live particle lifetimes.
    #[inline]
    pub fn lifetimes_mut(&mut self) -> &mut [f32] {
        &mut self.lifetime[..self.count as usize]
    }

    /// Live particle colors, if the `color` field is enabled.
    #[inline]
    pub fn colors(&self) -> Option<&[Vec4]> {
        self.color.as_deref().map(|c| &c[..self.count as usize])
    }

    /// Mutable live particle colors, if the `color` field is enabled.
    #[inline]
    pub fn colors_mut(&mut self) -> Option<&mut [Vec4]> {
        let count = self.count as usize;
        self.color.as_deref_mut().map(|c| &mut c[..count])
    }

    /// Live particle sizes, if the `size` field is enabled.
    #[inline]
    pub fn sizes(&self) -> Option<&[f32]> {
        self.size.as_deref().map(|s| &s[..self.count as usize])
    }

    /// Mutable live particle sizes, if the `size` field is enabled.
    #[inline]
    pub fn sizes_mut(&mut self) -> Option<&mut [f32]> {
        let count = self.count as usize;
        self.size.as_deref_mut().map(|s| &mut s[..count])
    }

    /// Live particle rotations, if the `rotation` field is enabled.
    #[inline]
    pub fn rotations(&self) -> Option<&[f32]> {
        self.rotation.as_deref().map(|r| &r[..self.count as usize])
    }

    /// Mutable live particle rotations, if the `rotation` field is enabled.
    #[inline]
    pub fn rotations_mut(&mut self) -> Option<&mut [f32]> {
        let count = self.count as usize;
        self.rotation.as_deref_mut().map(|r| &mut r[..count])
    }

    /// Live particle angular velocities, if the field is enabled.
    #[inline]
    pub fn angular_velocities(&self) -> Option<&[f32]> {
        self.angular_velocity
            .as_deref()
            .map(|a| &a[..self.count as usize])
    }

    /// Mutable live particle angular velocities, if the field is enabled.
    #[inline]
    pub fn angular_velocities_mut(&mut self) -> Option<&mut [f32]> {
        let count = self.count as usize;
        self.angular_velocity
            .as_deref_mut()
            .map(|a| &mut a[..count])
    }

    /// Live particle custom data, if the `custom_data` field is enabled.
    #[inline]
    pub fn custom_data(&self) -> Option<&[[f32; 4]]> {
        self.custom_data
            .as_deref()
            .map(|d| &d[..self.count as usize])
    }

    /// Mutable live particle custom data, if the field is enabled.
    #[inline]
    pub fn custom_data_mut(&mut self) -> Option<&mut [[f32; 4]]> {
        let count = self.count as usize;
        self.custom_data.as_deref_mut().map(|d| &mut d[..count])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn push_respects_capacity() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(3);
        assert!(buf.is_empty());
        assert_eq!(buf.push(Vec3::ZERO, Vec3::ZERO, 1.0), Some(0));
        assert_eq!(buf.push(Vec3::ZERO, Vec3::ZERO, 1.0), Some(1));
        assert_eq!(buf.push(Vec3::ZERO, Vec3::ZERO, 1.0), Some(2));
        assert!(buf.is_full());
        // Pushing when full is a no-op returning None; count is unchanged.
        assert_eq!(buf.push(Vec3::ZERO, Vec3::ZERO, 1.0), None);
        assert_eq!(buf.count(), 3);
        assert_eq!(buf.count(), buf.capacity());
    }

    #[test]
    fn with_capacity_clamps_to_max() {
        // A hostile/typo'd max_particles near u32::MAX must NOT allocate
        // gigabytes: the requested capacity is clamped to MAX_PARTICLE_CAPACITY.
        // `capacity` is the exact length the SoA arrays were `vec![..]`'d to
        // (`cap = capacity as usize`), so asserting on it proves the backing
        // storage was sized to the clamp, not to u32::MAX.
        let buf = ParticleBuffer::<Vec3>::with_capacity(u32::MAX);
        assert_eq!(buf.capacity(), MAX_PARTICLE_CAPACITY);
        assert_eq!(buf.position.len(), MAX_PARTICLE_CAPACITY as usize);
        assert!(buf.is_empty());
    }

    #[test]
    fn with_capacity_leaves_in_range_values_unchanged() {
        // A sane capacity (well under the cap) is preserved exactly.
        let buf = ParticleBuffer::<Vec3>::with_capacity(1000);
        assert_eq!(buf.capacity(), 1000);
        assert_eq!(buf.position.len(), 1000);
    }

    #[test]
    fn push_sets_age_zero_and_lifetime() {
        let mut buf = ParticleBuffer::<Vec2>::with_capacity(2);
        buf.push(Vec2::new(1.0, 2.0), Vec2::new(3.0, 4.0), 5.0);
        assert_eq!(buf.positions(), &[Vec2::new(1.0, 2.0)]);
        assert_eq!(buf.velocities(), &[Vec2::new(3.0, 4.0)]);
        assert_eq!(buf.ages(), &[0.0]);
        assert_eq!(buf.lifetimes(), &[5.0]);
    }

    #[test]
    fn swap_remove_middle_moves_last() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(4);
        buf.push(Vec3::new(0.0, 0.0, 0.0), Vec3::ZERO, 1.0);
        buf.push(Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO, 1.0);
        buf.push(Vec3::new(2.0, 0.0, 0.0), Vec3::ZERO, 1.0);
        buf.push(Vec3::new(3.0, 0.0, 0.0), Vec3::ZERO, 1.0);
        assert_eq!(buf.count(), 4);

        // Remove index 1: the last element (index 3) should land in slot 1.
        buf.swap_remove(1);
        assert_eq!(buf.count(), 3);
        assert_eq!(buf.positions().len(), 3);
        assert_eq!(buf.positions()[1], Vec3::new(3.0, 0.0, 0.0));
        // Untouched neighbours stay put.
        assert_eq!(buf.positions()[0], Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(buf.positions()[2], Vec3::new(2.0, 0.0, 0.0));
    }

    #[test]
    fn swap_remove_last_just_decrements() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(3);
        buf.push(Vec3::new(0.0, 0.0, 0.0), Vec3::ZERO, 1.0);
        buf.push(Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO, 1.0);
        buf.swap_remove(1);
        assert_eq!(buf.count(), 1);
        assert_eq!(buf.positions(), &[Vec3::new(0.0, 0.0, 0.0)]);
    }

    #[test]
    fn enable_color_tracks_count() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(4);
        assert!(buf.colors().is_none());
        buf.enable_color();
        // enable is idempotent.
        buf.enable_color();
        assert_eq!(buf.colors().map(<[Vec4]>::len), Some(0));

        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        // Color slice length tracks count and the default slot exists.
        assert_eq!(buf.colors().map(<[Vec4]>::len), Some(2));
        assert_eq!(buf.colors().unwrap()[0], Vec4::ONE);
    }

    #[test]
    fn clear_resets_count_without_dealloc() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        buf.clear();
        assert!(buf.is_empty());
        assert_eq!(buf.capacity(), 2);
    }

    #[test]
    #[should_panic(expected = "out of bounds")]
    fn swap_remove_out_of_bounds_panics() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        buf.swap_remove(1);
    }

    #[test]
    fn particle_vec_helpers() {
        assert_eq!(<Vec3 as ParticleVec>::zero(), Vec3::ZERO);
        assert_eq!(<Vec2 as ParticleVec>::zero(), Vec2::ZERO);
        assert_eq!(ParticleVec::length(Vec3::new(3.0, 4.0, 0.0)), 5.0);
        // normalize_or_zero of the zero vector must not be NaN.
        assert_eq!(ParticleVec::normalize_or_zero(Vec3::ZERO), Vec3::ZERO);
        assert!(ParticleVec::normalize_or_zero(Vec2::new(2.0, 0.0))
            .abs_diff_eq(Vec2::new(1.0, 0.0), 1e-6));
    }

    /// One step in the randomized swap-remove contiguity property test.
    #[derive(Clone, Debug)]
    enum Op {
        /// Push a particle whose position encodes a unique tag.
        Push(f32),
        /// Swap-remove the live particle at the given fraction of `count`.
        SwapRemove(f64),
    }

    fn op_strategy() -> impl Strategy<Value = Op> {
        prop_oneof![
            (0.0f32..1.0e6).prop_map(Op::Push),
            (0.0f64..1.0).prop_map(Op::SwapRemove),
        ]
    }

    proptest! {
        /// The phase-gate property: after any sequence of push/swap_remove ops,
        /// the buffer stays contiguous and matches a reference `Vec` model that
        /// applies the identical swap-remove logic.
        #[test]
        fn swap_remove_keeps_buffer_contiguous(
            capacity in 1u32..=64,
            ops in proptest::collection::vec(op_strategy(), 0..300),
        ) {
            let mut buf = ParticleBuffer::<Vec3>::with_capacity(capacity);
            // Exercise swap-remove across an optional array too.
            buf.enable_color();

            // Reference model: each element is the unique tag of a live particle.
            let mut model: Vec<f32> = Vec::new();

            for op in ops {
                match op {
                    Op::Push(tag) => {
                        let pos = Vec3::new(tag, 0.0, 0.0);
                        let result = buf.push(pos, Vec3::ZERO, 1.0);
                        if (model.len() as u32) < capacity {
                            prop_assert_eq!(result, Some(model.len() as u32));
                            model.push(tag);
                        } else {
                            prop_assert_eq!(result, None);
                        }
                    }
                    Op::SwapRemove(frac) => {
                        if model.is_empty() {
                            continue;
                        }
                        let count = model.len();
                        // Map fraction to a valid in-bounds index.
                        let idx = ((frac * count as f64) as usize).min(count - 1);

                        buf.swap_remove(idx as u32);

                        // Apply the same swap-remove logic to the model.
                        let last = model.len() - 1;
                        model.swap(idx, last);
                        model.pop();

                        // The value now at slot idx must match the model (which
                        // is the previously-last element, unless idx was last).
                        if idx < model.len() {
                            prop_assert_eq!(buf.positions()[idx].x, model[idx]);
                        }
                    }
                }

                // Count agrees with the model.
                prop_assert_eq!(buf.count() as usize, model.len());

                // Every count-bounded slice is hole-free (length == count).
                prop_assert_eq!(buf.positions().len(), model.len());
                prop_assert_eq!(buf.velocities().len(), model.len());
                prop_assert_eq!(buf.ages().len(), model.len());
                prop_assert_eq!(buf.lifetimes().len(), model.len());
                prop_assert_eq!(buf.colors().map(<[Vec4]>::len), Some(model.len()));

                // The full live tag multiset matches the model exactly.
                let live: Vec<f32> = buf.positions().iter().map(|p| p.x).collect();
                prop_assert_eq!(&live, &model);
            }
        }
    }
}
