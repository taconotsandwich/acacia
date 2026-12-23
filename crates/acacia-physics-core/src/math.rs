use core::ops::{Add, AddAssign, DerefMut, Mul, Sub, SubAssign};

use acacia_ecs::Resource;
use glam::{Vec2, Vec3};

use crate::character::{CharacterMotionBuffer, CharacterMotionBuffer2D, CharacterMotionBuffer3D};

mod sealed {
    pub trait Sealed {}
    impl Sealed for glam::Vec2 {}
    impl Sealed for glam::Vec3 {}
}

/// Sealed vector abstraction over [`Vec2`] and [`Vec3`] for shared physics
/// components, resources, and solvers.
pub trait PhysicsVector:
    sealed::Sealed
    + Copy
    + Clone
    + Default
    + PartialEq
    + Send
    + Sync
    + 'static
    + Add<Output = Self>
    + AddAssign
    + Sub<Output = Self>
    + SubAssign
    + Mul<f32, Output = Self>
    + core::ops::Neg<Output = Self>
{
    const ZERO: Self;
    const UP: Self;
    const COLLIDER_PROPS_NAME: &'static str;
    const CHARACTER_CONTROLLER_NAME: &'static str;
    const JOINT_NAME: &'static str;

    /// The resource the character motions of this dimension queue in.
    type MotionBuffer: Resource + DerefMut<Target = CharacterMotionBuffer<Self>>;

    fn y(self) -> f32;
    fn dot(self, rhs: Self) -> f32;
    fn length(self) -> f32;
    fn length_squared(self) -> f32;
    fn normalize_or_zero(self) -> Self;
    fn is_finite(self) -> bool;
}

impl PhysicsVector for Vec2 {
    const ZERO: Self = Vec2::ZERO;
    const UP: Self = Vec2::Y;
    const COLLIDER_PROPS_NAME: &'static str = "ColliderProps2D";
    const CHARACTER_CONTROLLER_NAME: &'static str = "CharacterController2D";
    const JOINT_NAME: &'static str = "Joint2D";

    type MotionBuffer = CharacterMotionBuffer2D;

    fn y(self) -> f32 {
        self.y
    }

    fn dot(self, rhs: Self) -> f32 {
        Vec2::dot(self, rhs)
    }

    fn length(self) -> f32 {
        Vec2::length(self)
    }

    fn length_squared(self) -> f32 {
        Vec2::length_squared(self)
    }

    fn normalize_or_zero(self) -> Self {
        Vec2::normalize_or_zero(self)
    }

    fn is_finite(self) -> bool {
        Vec2::is_finite(self)
    }
}

impl PhysicsVector for Vec3 {
    const ZERO: Self = Vec3::ZERO;
    const UP: Self = Vec3::Y;
    const COLLIDER_PROPS_NAME: &'static str = "ColliderProps3D";
    const CHARACTER_CONTROLLER_NAME: &'static str = "CharacterController3D";
    const JOINT_NAME: &'static str = "Joint3D";

    type MotionBuffer = CharacterMotionBuffer3D;

    fn y(self) -> f32 {
        self.y
    }

    fn dot(self, rhs: Self) -> f32 {
        Vec3::dot(self, rhs)
    }

    fn length(self) -> f32 {
        Vec3::length(self)
    }

    fn length_squared(self) -> f32 {
        Vec3::length_squared(self)
    }

    fn normalize_or_zero(self) -> Self {
        Vec3::normalize_or_zero(self)
    }

    fn is_finite(self) -> bool {
        Vec3::is_finite(self)
    }
}
