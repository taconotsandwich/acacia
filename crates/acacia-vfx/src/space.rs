//! What the simulation needs to know about a dimension: how its vectors
//! rotate, how its emitter shapes sample, and where an emitter sits.
//!
//! The 3D and 2D emitters share one simulation written over [`SimVec`]:
//! `Vec3` rotates by a quaternion, `Vec2` by an angle in the XY plane.

use glam::{Quat, Vec2, Vec3};

use crate::buffer::ParticleVec;
use crate::compiled::CompiledShape;
use crate::curve::Lerp;
use crate::events::ParticleDimension;
use crate::random::ParticleRandom;

/// Precomputed surface data a `MeshSurface` shape samples. Only 3D builds can
/// produce it; in a 2D-only build the type is uninhabited.
#[cfg(feature = "particles3d")]
pub(crate) use crate::shape::MeshSampleData as SurfaceSamples;

/// Precomputed surface data a `MeshSurface` shape samples. Only 3D builds can
/// produce it; in a 2D-only build the type is uninhabited.
#[cfg(not(feature = "particles3d"))]
#[derive(Debug)]
pub(crate) enum SurfaceSamples {}

/// A particle vector type the simulation can run in.
pub(crate) trait SimVec:
    ParticleVec + Lerp + PartialEq + std::fmt::Debug + Send + Sync + 'static
{
    /// How an emitter in this dimension is oriented.
    type Rotation: Copy + std::fmt::Debug + PartialEq + Default + Send + Sync + 'static;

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
    fn rotation_quat(rotation: Self::Rotation) -> Quat;

    /// Sample a `(position, direction)` pair from `shape` in the emitter's
    /// frame, with the shape options applied.
    fn sample_shape(
        shape: &CompiledShape,
        random: ParticleRandom,
        mesh: Option<&SurfaceSamples>,
    ) -> (Self, Self);
}

impl SimVec for Vec3 {
    type Rotation = Quat;
    const DIMENSION: ParticleDimension = ParticleDimension::D3;

    #[inline]
    fn rotate(rotation: Quat, v: Vec3) -> Vec3 {
        rotation * v
    }

    #[inline]
    fn unrotate(rotation: Quat, v: Vec3) -> Vec3 {
        rotation.inverse() * v
    }

    #[inline]
    fn rotation_quat(rotation: Quat) -> Quat {
        rotation
    }

    fn rotation_from_dir(dir: Vec3) -> Quat {
        if dir.is_finite() && dir.length_squared() > 1.0e-12 {
            Quat::from_rotation_arc(Vec3::Y, dir.normalize())
        } else {
            Quat::IDENTITY
        }
    }

    fn sample_shape(
        shape: &CompiledShape,
        random: ParticleRandom,
        mesh: Option<&SurfaceSamples>,
    ) -> (Vec3, Vec3) {
        shape.sample_3d(random, mesh)
    }
}

impl SimVec for Vec2 {
    type Rotation = f32;
    const DIMENSION: ParticleDimension = ParticleDimension::D2;

    #[inline]
    fn rotate(angle: f32, v: Vec2) -> Vec2 {
        Vec2::from_angle(angle).rotate(v)
    }

    #[inline]
    fn unrotate(angle: f32, v: Vec2) -> Vec2 {
        Vec2::from_angle(-angle).rotate(v)
    }

    #[inline]
    fn rotation_quat(angle: f32) -> Quat {
        Quat::from_rotation_z(angle)
    }

    fn rotation_from_dir(dir: Vec2) -> f32 {
        if dir.is_finite() && dir.length_squared() > 1.0e-12 {
            dir.y.atan2(dir.x) - std::f32::consts::FRAC_PI_2
        } else {
            0.0
        }
    }

    fn sample_shape(
        shape: &CompiledShape,
        random: ParticleRandom,
        _mesh: Option<&SurfaceSamples>,
    ) -> (Vec2, Vec2) {
        shape.sample_2d(random)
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
