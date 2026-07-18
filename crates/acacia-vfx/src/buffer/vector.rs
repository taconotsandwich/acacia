use std::ops::{Add, Mul};

use glam::{Vec2, Vec3};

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
