use acacia_core::engine::ToScript;
use std::ops::{Add, Mul};

use acacia_core::Noise;
use glam::{Quat, Vec2, Vec3};

/// Vector type usable as a particle position/velocity.
///
/// Implemented for both [`glam::Vec3`] (3D emitters) and [`glam::Vec2`] (2D
/// emitters) so that spawn, modifier, and kill logic can be written once and
/// monomorphized per dimension.
pub trait ParticleVec: Copy + Default + Add<Output = Self> + Mul<f32, Output = Self> {
    /// An orientation in this dimension: a unit quaternion in 3D, an angle
    /// in radians (counterclockwise about `+Z`) in 2D. Particles and
    /// emitters both turn by it.
    type Rotation: Copy + std::fmt::Debug + PartialEq + Default + Send + Sync + 'static;

    /// A particle's angular velocity: radians per second about each axis of
    /// the particle's own frame in 3D, about `+Z` in 2D.
    type Spin: Copy + std::fmt::Debug + PartialEq + Default + Send + Sync + 'static;

    /// `rotation` in the four rotation lanes of a GPU particle: the
    /// quaternion's `x, y, z, w` in 3D, the angle then zeros in 2D.
    fn rotation_lanes(rotation: Self::Rotation) -> [f32; 4];

    /// The rotation four GPU rotation lanes hold.
    fn rotation_from_lanes(lanes: [f32; 4]) -> Self::Rotation;

    /// `spin` in the three angular-velocity lanes of a GPU particle: `x, y,
    /// z` in 3D, the rate then zeros in 2D.
    fn spin_lanes(spin: Self::Spin) -> [f32; 3];

    /// The angular velocity three GPU angular-velocity lanes hold.
    fn spin_from_lanes(lanes: [f32; 3]) -> Self::Spin;

    /// The additive identity (zero vector).
    fn zero() -> Self;
    /// The Euclidean length (magnitude) of the vector.
    fn length(self) -> f32;

    /// Construct a vector with every component set to `value` (broadcast).
    ///
    /// Used to add a scalar (e.g. a time-scroll offset) uniformly to every
    /// component of a sample point.
    fn splat(value: f32) -> Self;

    /// Project a [`Vec3`] down to this dimension.
    ///
    /// This is the bridge used when evaluating [`crate::ModifierDesc`] and
    /// shape vectors (which store vector-valued fields as `Vec3`) in either
    /// dimension. For `Vec3` this is the identity; for `Vec2` it keeps the
    /// `xy` components and drops `z`.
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
    /// underlying smooth potential field: [`Noise`] fBm with seed 0, summed
    /// over `octaves` of value noise at doubling frequency and halving
    /// amplitude (octaves are clamped to `1..=8`).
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
    type Rotation = Quat;
    type Spin = Vec3;

    #[inline]
    fn rotation_lanes(rotation: Quat) -> [f32; 4] {
        rotation.to_array()
    }

    #[inline]
    fn rotation_from_lanes(lanes: [f32; 4]) -> Quat {
        Quat::from_array(lanes)
    }

    #[inline]
    fn spin_lanes(spin: Vec3) -> [f32; 3] {
        spin.to_array()
    }

    #[inline]
    fn spin_from_lanes(lanes: [f32; 3]) -> Vec3 {
        Vec3::from_array(lanes)
    }

    #[inline]
    fn zero() -> Self {
        Vec3::ZERO
    }

    #[inline]
    fn length(self) -> f32 {
        Vec3::length(self)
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
        let p0_y1 = Noise::fbm_3d((p + Vec3::new(0.0, EPS, 0.0)).to_script(), octaves, 0);
        let p0_y0 = Noise::fbm_3d((p - Vec3::new(0.0, EPS, 0.0)).to_script(), octaves, 0);
        let p0_z1 = Noise::fbm_3d((p + Vec3::new(0.0, 0.0, EPS)).to_script(), octaves, 0);
        let p0_z0 = Noise::fbm_3d((p - Vec3::new(0.0, 0.0, EPS)).to_script(), octaves, 0);
        // Potential component 1 (offset region) along x and z.
        let p1_x1 = Noise::fbm_3d((p + Vec3::new(EPS, 0.0, 0.0) + OFF1).to_script(), octaves, 0);
        let p1_x0 = Noise::fbm_3d((p - Vec3::new(EPS, 0.0, 0.0) + OFF1).to_script(), octaves, 0);
        let p1_z1 = Noise::fbm_3d((p + Vec3::new(0.0, 0.0, EPS) + OFF1).to_script(), octaves, 0);
        let p1_z0 = Noise::fbm_3d((p - Vec3::new(0.0, 0.0, EPS) + OFF1).to_script(), octaves, 0);
        // Potential component 2 (offset region) along x and y.
        let p2_x1 = Noise::fbm_3d((p + Vec3::new(EPS, 0.0, 0.0) + OFF2).to_script(), octaves, 0);
        let p2_x0 = Noise::fbm_3d((p - Vec3::new(EPS, 0.0, 0.0) + OFF2).to_script(), octaves, 0);
        let p2_y1 = Noise::fbm_3d((p + Vec3::new(0.0, EPS, 0.0) + OFF2).to_script(), octaves, 0);
        let p2_y0 = Noise::fbm_3d((p - Vec3::new(0.0, EPS, 0.0) + OFF2).to_script(), octaves, 0);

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
    type Rotation = f32;
    type Spin = f32;

    #[inline]
    fn rotation_lanes(angle: f32) -> [f32; 4] {
        [angle, 0.0, 0.0, 0.0]
    }

    #[inline]
    fn rotation_from_lanes(lanes: [f32; 4]) -> f32 {
        lanes[0]
    }

    #[inline]
    fn spin_lanes(rate: f32) -> [f32; 3] {
        [rate, 0.0, 0.0]
    }

    #[inline]
    fn spin_from_lanes(lanes: [f32; 3]) -> f32 {
        lanes[0]
    }

    #[inline]
    fn zero() -> Self {
        Vec2::ZERO
    }

    #[inline]
    fn length(self) -> f32 {
        Vec2::length(self)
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
        let psi_x1 = Noise::fbm_2d((p + Vec2::new(EPS, 0.0)).to_script(), octaves, 0);
        let psi_x0 = Noise::fbm_2d((p - Vec2::new(EPS, 0.0)).to_script(), octaves, 0);
        let psi_y1 = Noise::fbm_2d((p + Vec2::new(0.0, EPS)).to_script(), octaves, 0);
        let psi_y0 = Noise::fbm_2d((p - Vec2::new(0.0, EPS)).to_script(), octaves, 0);
        let inv = 1.0 / (2.0 * EPS);
        let dpsi_dx = (psi_x1 - psi_x0) * inv;
        let dpsi_dy = (psi_y1 - psi_y0) * inv;
        Vec2::new(dpsi_dy, -dpsi_dx)
    }
}
