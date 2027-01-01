use core::ops::{Add, AddAssign, DerefMut, Mul, Sub, SubAssign};

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Vector2, Vector3};
use acacia_ecs::Resource;

use crate::character::{CharacterMotionBuffer, CharacterMotionBuffer2D, CharacterMotionBuffer3D};

mod sealed {
    pub trait Sealed {}
    impl Sealed for acacia_core::Vector2 {}
    impl Sealed for acacia_core::Vector3 {}
}

/// Sealed vector abstraction over [`Vector2`] and [`Vector3`] for shared physics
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
    const COLLIDER_NAME: &'static str;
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
    /// Whether every component is finite and greater than zero.
    fn is_all_positive(self) -> bool;
}

impl PhysicsVector for Vector2 {
    const ZERO: Self = Vector2::ZERO;
    const UP: Self = Vector2::UNIT_Y;
    const COLLIDER_NAME: &'static str = "Collider2D";
    const CHARACTER_CONTROLLER_NAME: &'static str = "CharacterController2D";
    const JOINT_NAME: &'static str = "Joint2D";

    type MotionBuffer = CharacterMotionBuffer2D;

    fn y(self) -> f32 {
        self.y
    }

    fn dot(self, rhs: Self) -> f32 {
        Vector2::dot(self, rhs)
    }

    fn length(self) -> f32 {
        Vector2::length(self)
    }

    fn length_squared(self) -> f32 {
        Vector2::length_squared(self)
    }

    fn normalize_or_zero(self) -> Self {
        self.to_glam().normalize_or_zero().to_script()
    }

    fn is_finite(self) -> bool {
        Vector2::is_finite(self)
    }

    fn is_all_positive(self) -> bool {
        Vector2::is_finite(self) && self.x > 0.0 && self.y > 0.0
    }
}

impl PhysicsVector for Vector3 {
    const ZERO: Self = Vector3::ZERO;
    const UP: Self = Vector3::UNIT_Y;
    const COLLIDER_NAME: &'static str = "Collider3D";
    const CHARACTER_CONTROLLER_NAME: &'static str = "CharacterController3D";
    const JOINT_NAME: &'static str = "Joint3D";

    type MotionBuffer = CharacterMotionBuffer3D;

    fn y(self) -> f32 {
        self.y
    }

    fn dot(self, rhs: Self) -> f32 {
        Vector3::dot(self, rhs)
    }

    fn length(self) -> f32 {
        Vector3::length(self)
    }

    fn length_squared(self) -> f32 {
        Vector3::length_squared(self)
    }

    fn normalize_or_zero(self) -> Self {
        self.to_glam().normalize_or_zero().to_script()
    }

    fn is_finite(self) -> bool {
        Vector3::is_finite(self)
    }

    fn is_all_positive(self) -> bool {
        Vector3::is_finite(self) && self.x > 0.0 && self.y > 0.0 && self.z > 0.0
    }
}
