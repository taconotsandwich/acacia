//! What the simulation needs to know about a dimension: how its vectors
//! rotate, how its emitter shapes sample, and where an emitter sits.
//!
//! The 3D and 2D emitters share one simulation written over [`SimVec`]:
//! `Vector3` rotates by a quaternion, `Vector2` by an angle in the XY plane.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Quaternion, Vector2, Vector3};
use glam::{Quat, Vec2, Vec3};

use crate::buffer::ParticleVec;
use crate::events::ParticleDimension;

/// A particle vector type the simulation can run in.
pub trait SimVec: ParticleVec + PartialEq + std::fmt::Debug + Send + Sync + 'static {
    /// The emitter component this dimension belongs to, named in events.
    const DIMENSION: ParticleDimension;

    /// Rotate `v` by `rotation`.
    fn rotate(rotation: Self::Rotation, v: Self) -> Self;

    /// Rotate `v` by the inverse of `rotation`.
    fn unrotate(rotation: Self::Rotation, v: Self) -> Self;

    /// The rotation that turns the shape axis (`+Y`) toward `dir` (identity
    /// for a zero or non-finite `dir`).
    fn rotation_from_dir(dir: Self) -> Self::Rotation;

    /// `rotation` as a quaternion: itself in 3D, a turn about `+Z` in 2D
    /// (the GPU kernels rotate both dimensions this way).
    fn rotation_quat(rotation: Self::Rotation) -> Quaternion;

    /// The rotation an authored angle gives a particle: a turn of `angle`
    /// about the particle's facing axis, `+Y` in 3D (the axis a mesh
    /// particle yaws about and a billboard rolls about), `+Z` in 2D.
    fn rotation_from_angle(angle: f32) -> Self::Rotation;

    /// The angular velocity an authored rate gives a particle: `rate`
    /// radians per second about the same axis.
    fn spin_from_rate(rate: f32) -> Self::Spin;

    /// `start` turned by `spin` for `age` seconds, the spin taken in the
    /// particle's own frame: `start` times the turn by the scaled axis
    /// `spin * age` in 3D, `start + spin * age` in 2D.
    fn spun(start: Self::Rotation, spin: Self::Spin, age: f32) -> Self::Rotation;

    /// `rotation` turned further by `angle` about the particle's facing axis,
    /// as a rotation modifier does.
    fn turned(rotation: Self::Rotation, angle: f32) -> Self::Rotation;

    /// Whether `rotation` orients an emitter: it is finite and, in 3D, has a
    /// length.
    fn is_rotation(rotation: Self::Rotation) -> bool;

    /// A rotation from untrusted input: in 3D the quaternion normalized, or
    /// the identity when it is not finite or has no length; in 2D the angle,
    /// or `0` when it is not finite.
    fn finite_rotation(rotation: Self::Rotation) -> Self::Rotation;

    /// An angular velocity from untrusted input, every non-finite component
    /// zeroed.
    fn finite_spin(spin: Self::Spin) -> Self::Spin;
}

impl SimVec for Vector3 {
    const DIMENSION: ParticleDimension = ParticleDimension::D3;

    #[inline]
    fn rotate(rotation: Quaternion, v: Vector3) -> Vector3 {
        v.transform_by_quaternion(rotation)
    }

    #[inline]
    fn unrotate(rotation: Quaternion, v: Vector3) -> Vector3 {
        v.transform_by_quaternion(rotation.inverse())
    }

    #[inline]
    fn rotation_quat(rotation: Quaternion) -> Quaternion {
        rotation
    }

    fn rotation_from_dir(dir: Vector3) -> Quaternion {
        if dir.is_finite() && dir.length_squared() > 1.0e-12 {
            Quat::from_rotation_arc(Vec3::Y, dir.normalize().to_glam()).to_script()
        } else {
            Quaternion::IDENTITY
        }
    }

    #[inline]
    fn rotation_from_angle(angle: f32) -> Quaternion {
        Quaternion::create_from_axis_angle(Vector3::UNIT_Y, angle)
    }

    #[inline]
    fn spin_from_rate(rate: f32) -> Vector3 {
        Vector3::new(0.0, rate, 0.0)
    }

    #[inline]
    fn spun(start: Quaternion, spin: Vector3, age: f32) -> Quaternion {
        start * Quat::from_scaled_axis((spin * age).to_glam()).to_script()
    }

    #[inline]
    fn turned(rotation: Quaternion, angle: f32) -> Quaternion {
        rotation * Quaternion::create_from_axis_angle(Vector3::UNIT_Y, angle)
    }

    fn is_rotation(rotation: Quaternion) -> bool {
        let length_squared = rotation.length_squared();
        rotation.is_finite() && length_squared.is_finite() && length_squared > 0.0
    }

    fn finite_rotation(rotation: Quaternion) -> Quaternion {
        if Self::is_rotation(rotation) {
            rotation.normalize()
        } else {
            Quaternion::IDENTITY
        }
    }

    fn finite_spin(spin: Vector3) -> Vector3 {
        let finite = |value: f32| if value.is_finite() { value } else { 0.0 };
        Vector3::new(finite(spin.x), finite(spin.y), finite(spin.z))
    }
}

impl SimVec for Vector2 {
    const DIMENSION: ParticleDimension = ParticleDimension::D2;

    #[inline]
    fn rotate(angle: f32, v: Vector2) -> Vector2 {
        Vec2::from_angle(angle).rotate(v.to_glam()).to_script()
    }

    #[inline]
    fn unrotate(angle: f32, v: Vector2) -> Vector2 {
        Vec2::from_angle(-angle).rotate(v.to_glam()).to_script()
    }

    #[inline]
    fn rotation_quat(angle: f32) -> Quaternion {
        Quaternion::create_from_axis_angle(Vector3::UNIT_Z, angle)
    }

    fn rotation_from_dir(dir: Vector2) -> f32 {
        if dir.is_finite() && dir.length_squared() > 1.0e-12 {
            dir.y.atan2(dir.x) - std::f32::consts::FRAC_PI_2
        } else {
            0.0
        }
    }

    #[inline]
    fn rotation_from_angle(angle: f32) -> f32 {
        angle
    }

    #[inline]
    fn spin_from_rate(rate: f32) -> f32 {
        rate
    }

    #[inline]
    fn spun(start: f32, spin: f32, age: f32) -> f32 {
        start + spin * age
    }

    #[inline]
    fn turned(rotation: f32, angle: f32) -> f32 {
        rotation + angle
    }

    fn is_rotation(angle: f32) -> bool {
        angle.is_finite()
    }

    fn finite_rotation(angle: f32) -> f32 {
        if Self::is_rotation(angle) { angle } else { 0.0 }
    }

    fn finite_spin(rate: f32) -> f32 {
        if rate.is_finite() { rate } else { 0.0 }
    }
}

/// Where an emitter is this frame: its world position and orientation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EmitterTransform<V: SimVec> {
    /// World position.
    pub position: V,
    /// World orientation.
    pub rotation: V::Rotation,
}

impl<V: SimVec> Default for EmitterTransform<V> {
    fn default() -> Self {
        Self {
            position: V::zero(),
            rotation: V::Rotation::default(),
        }
    }
}

impl<V: SimVec> EmitterTransform<V> {
    /// A transform at `position` with `rotation`.
    pub(crate) fn new(position: V, rotation: V::Rotation) -> Self {
        Self { position, rotation }
    }

    /// Map a point in the emitter's frame to world space.
    #[inline]
    pub(crate) fn point_to_world(&self, point: V) -> V {
        V::rotate(self.rotation, point) + self.position
    }

    /// Map a world-space point into the emitter's frame.
    #[inline]
    pub(crate) fn point_to_local(&self, point: V) -> V {
        V::unrotate(self.rotation, point + self.position * -1.0)
    }

    /// Map a direction in the emitter's frame to world space.
    #[inline]
    pub(crate) fn vector_to_world(&self, vector: V) -> V {
        V::rotate(self.rotation, vector)
    }

    /// Map a world-space direction into the emitter's frame.
    #[inline]
    pub(crate) fn vector_to_local(&self, vector: V) -> V {
        V::unrotate(self.rotation, vector)
    }
}

/// Where simulated particles live: in world space, or in the emitter's frame.
///
/// Converts between the space particle state is stored in and world space,
/// which events, collision queries and rendering use.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SimFrame<V: SimVec> {
    /// The emitter's transform this step.
    pub transform: EmitterTransform<V>,
    /// Whether particle state is stored in the emitter's frame.
    pub local: bool,
}

impl<V: SimVec> SimFrame<V> {
    /// A stored position in world space.
    #[inline]
    pub(crate) fn point_to_world(&self, point: V) -> V {
        if self.local {
            self.transform.point_to_world(point)
        } else {
            point
        }
    }

    /// A world-space position in storage space.
    #[inline]
    pub(crate) fn point_from_world(&self, point: V) -> V {
        if self.local {
            self.transform.point_to_local(point)
        } else {
            point
        }
    }

    /// A stored vector in world space.
    #[inline]
    pub(crate) fn vector_to_world(&self, vector: V) -> V {
        if self.local {
            self.transform.vector_to_world(vector)
        } else {
            vector
        }
    }

    /// A world-space vector in storage space.
    #[inline]
    pub(crate) fn vector_from_world(&self, vector: V) -> V {
        if self.local {
            self.transform.vector_to_local(vector)
        } else {
            vector
        }
    }

    /// A vector authored in the emitter's frame, in storage space.
    #[inline]
    pub(crate) fn vector_from_emitter(&self, vector: V) -> V {
        if self.local {
            vector
        } else {
            self.transform.vector_to_world(vector)
        }
    }
}

#[cfg(test)]
#[path = "tests/space/mod.rs"]
mod tests;
