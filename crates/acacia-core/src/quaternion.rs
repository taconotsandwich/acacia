use core::ops::{Add, Mul, Neg, Sub};

use crate::tuple_serde::tuple_serde;
use crate::{Matrix4x4, Vector3, Vector4};

/// The cosine above which [`Quaternion::slerp`] interpolates linearly, since
/// the two rotations are too close to divide by the sine between them.
const SLERP_LINEAR_COSINE: f32 = 1.0 - 1e-6;

/// A rotation as a unit quaternion, the twin of `System.Numerics.Quaternion`.
///
/// `a * b` turns by `b` first and then by `a`, the opposite order of
/// [`Matrix4x4`]. The default is [`Self::IDENTITY`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quaternion {
    /// The x component of the vector part.
    pub x: f32,
    /// The y component of the vector part.
    pub y: f32,
    /// The z component of the vector part.
    pub z: f32,
    /// The rotation part.
    pub w: f32,
}

impl Quaternion {
    /// No rotation, `(0, 0, 0, 1)`.
    pub const IDENTITY: Self = Self::new(0.0, 0.0, 0.0, 1.0);

    /// Creates a quaternion from its components.
    pub const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    /// The quaternion of the components `x`, `y`, `z` and `w`, in that order.
    pub const fn from_array([x, y, z, w]: [f32; 4]) -> Self {
        Self::new(x, y, z, w)
    }

    /// The components `x`, `y`, `z` and `w`, in that order.
    pub const fn to_array(self) -> [f32; 4] {
        [self.x, self.y, self.z, self.w]
    }

    /// The turn by `angle` radians around the unit vector `axis`.
    pub fn create_from_axis_angle(axis: Vector3, angle: f32) -> Self {
        let (sin, cos) = libm::sincosf(angle * 0.5);
        Self::new(axis.x * sin, axis.y * sin, axis.z * sin, cos)
    }

    /// The rotation that rolls around z, then pitches around x, then yaws
    /// around y, each angle in radians.
    pub fn create_from_yaw_pitch_roll(yaw: f32, pitch: f32, roll: f32) -> Self {
        Self::create_from_axis_angle(Vector3::UNIT_Y, yaw)
            * Self::create_from_axis_angle(Vector3::UNIT_X, pitch)
            * Self::create_from_axis_angle(Vector3::UNIT_Z, roll)
    }

    /// The rotation of `matrix`, whose upper 3x3 part holds no scale or shear.
    pub fn create_from_rotation_matrix(matrix: Matrix4x4) -> Self {
        let m = matrix;
        let trace = m.m11 + m.m22 + m.m33;
        if trace > 0.0 {
            let s = libm::sqrtf(trace + 1.0);
            let half = 0.5 / s;
            return Self::new(
                (m.m23 - m.m32) * half,
                (m.m31 - m.m13) * half,
                (m.m12 - m.m21) * half,
                s * 0.5,
            );
        }
        if m.m11 >= m.m22 && m.m11 >= m.m33 {
            let s = libm::sqrtf(1.0 + m.m11 - m.m22 - m.m33);
            let half = 0.5 / s;
            Self::new(
                s * 0.5,
                (m.m12 + m.m21) * half,
                (m.m13 + m.m31) * half,
                (m.m23 - m.m32) * half,
            )
        } else if m.m22 > m.m33 {
            let s = libm::sqrtf(1.0 + m.m22 - m.m11 - m.m33);
            let half = 0.5 / s;
            Self::new(
                (m.m21 + m.m12) * half,
                s * 0.5,
                (m.m32 + m.m23) * half,
                (m.m31 - m.m13) * half,
            )
        } else {
            let s = libm::sqrtf(1.0 + m.m33 - m.m11 - m.m22);
            let half = 0.5 / s;
            Self::new(
                (m.m31 + m.m13) * half,
                (m.m32 + m.m23) * half,
                s * 0.5,
                (m.m12 - m.m21) * half,
            )
        }
    }

    /// Whether every component is neither infinite nor NaN.
    pub const fn is_finite(self) -> bool {
        self.components().is_finite()
    }

    /// Whether this is [`Self::IDENTITY`].
    pub fn is_identity(self) -> bool {
        self == Self::IDENTITY
    }

    /// The dot product of the two quaternions: the cosine of half the angle
    /// between two rotations.
    pub fn dot(self, other: Self) -> f32 {
        self.components().dot(other.components())
    }

    /// The length of the quaternion, 1 for a rotation.
    pub fn length(self) -> f32 {
        self.components().length()
    }

    /// The squared length of the quaternion.
    pub fn length_squared(self) -> f32 {
        self.components().length_squared()
    }

    /// The quaternion of length 1 in the same direction; not finite when the
    /// length is 0 or not finite.
    pub fn normalize(self) -> Self {
        Self::from_components(self.components().normalize())
    }

    /// The quaternion with its vector part negated: the opposite turn of a
    /// unit quaternion.
    pub fn conjugate(self) -> Self {
        Self::new(-self.x, -self.y, -self.z, self.w)
    }

    /// The opposite turn, also for a quaternion whose length is not 1.
    pub fn inverse(self) -> Self {
        self.conjugate() * (1.0 / self.length_squared())
    }

    /// The normalized linear interpolation to `other` the short way round;
    /// `amount` is not clamped.
    pub fn lerp(self, other: Self, amount: f32) -> Self {
        let other = if self.dot(other) >= 0.0 { other } else { -other };
        (self * (1.0 - amount) + other * amount).normalize()
    }

    /// The turn at constant speed to `other` the short way round; `amount` is
    /// not clamped.
    pub fn slerp(self, other: Self, amount: f32) -> Self {
        let cosine = self.dot(other);
        let (other, cosine) = if cosine < 0.0 {
            (-other, -cosine)
        } else {
            (other, cosine)
        };
        if cosine > SLERP_LINEAR_COSINE {
            return self * (1.0 - amount) + other * amount;
        }
        let angle = libm::acosf(cosine);
        let inverse_sine = 1.0 / libm::sinf(angle);
        self * (libm::sinf((1.0 - amount) * angle) * inverse_sine) + other * (libm::sinf(amount * angle) * inverse_sine)
    }

    const fn components(self) -> Vector4 {
        Vector4::from_array(self.to_array())
    }

    const fn from_components(components: Vector4) -> Self {
        Self::from_array(components.to_array())
    }
}

impl Default for Quaternion {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl From<[f32; 4]> for Quaternion {
    fn from(array: [f32; 4]) -> Self {
        Self::from_array(array)
    }
}

impl From<Quaternion> for [f32; 4] {
    fn from(value: Quaternion) -> Self {
        value.to_array()
    }
}

/// The turn by `other` and then by `self`.
impl Mul for Quaternion {
    type Output = Self;

    fn mul(self, other: Self) -> Self {
        let (a, b) = (self, other);
        Self::new(
            a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
            a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
            a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
            a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
        )
    }
}

impl Mul<f32> for Quaternion {
    type Output = Self;

    fn mul(self, scale: f32) -> Self {
        Self::from_components(self.components() * scale)
    }
}

impl Add for Quaternion {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::from_components(self.components() + other.components())
    }
}

impl Sub for Quaternion {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::from_components(self.components() - other.components())
    }
}

impl Neg for Quaternion {
    type Output = Self;

    fn neg(self) -> Self {
        Self::from_components(-self.components())
    }
}

tuple_serde!(Quaternion, f32, 4);

#[cfg(test)]
#[path = "tests/quaternion.rs"]
mod tests;
