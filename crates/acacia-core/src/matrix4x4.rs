use core::ops::Mul;

use crate::engine::{ToGlam, ToScript};
use crate::tuple_serde::tuple_serde;
use crate::{Matrix3x2, Quaternion, Vector3, Vector4};

/// A 4x4 matrix, the twin of `System.Numerics.Matrix4x4`.
///
/// Vectors are rows and multiply from the left, `v * m`, so `a * b` applies
/// `a` first and then `b`, and the translation is the fourth row. The fields
/// lie in memory row by row. The default is [`Self::IDENTITY`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix4x4 {
    pub m11: f32,
    pub m12: f32,
    pub m13: f32,
    pub m14: f32,
    pub m21: f32,
    pub m22: f32,
    pub m23: f32,
    pub m24: f32,
    pub m31: f32,
    pub m32: f32,
    pub m33: f32,
    pub m34: f32,
    pub m41: f32,
    pub m42: f32,
    pub m43: f32,
    pub m44: f32,
}

impl Matrix4x4 {
    /// The matrix that changes nothing.
    pub const IDENTITY: Self = Self::from_rows([Vector4::UNIT_X, Vector4::UNIT_Y, Vector4::UNIT_Z, Vector4::UNIT_W]);

    /// The matrix of 16 values, row by row.
    pub const fn from_array(array: [f32; 16]) -> Self {
        let [
            m11,
            m12,
            m13,
            m14,
            m21,
            m22,
            m23,
            m24,
            m31,
            m32,
            m33,
            m34,
            m41,
            m42,
            m43,
            m44,
        ] = array;
        Self {
            m11,
            m12,
            m13,
            m14,
            m21,
            m22,
            m23,
            m24,
            m31,
            m32,
            m33,
            m34,
            m41,
            m42,
            m43,
            m44,
        }
    }

    /// The 16 values, row by row.
    pub const fn to_array(self) -> [f32; 16] {
        [
            self.m11, self.m12, self.m13, self.m14, self.m21, self.m22, self.m23, self.m24, self.m31, self.m32,
            self.m33, self.m34, self.m41, self.m42, self.m43, self.m44,
        ]
    }

    /// The matrix that moves by `position`.
    pub const fn create_translation(position: Vector3) -> Self {
        Self::from_rows([
            Vector4::UNIT_X,
            Vector4::UNIT_Y,
            Vector4::UNIT_Z,
            Vector4::from_xyz(position, 1.0),
        ])
    }

    /// The matrix that scales each axis by the component of `scales`.
    pub const fn create_scale(scales: Vector3) -> Self {
        Self::from_rows([
            Vector4::new(scales.x, 0.0, 0.0, 0.0),
            Vector4::new(0.0, scales.y, 0.0, 0.0),
            Vector4::new(0.0, 0.0, scales.z, 0.0),
            Vector4::UNIT_W,
        ])
    }

    /// The matrix that turns by `angle` radians around the x axis.
    pub fn create_rotation_x(angle: f32) -> Self {
        Self::create_from_axis_angle(Vector3::UNIT_X, angle)
    }

    /// The matrix that turns by `angle` radians around the y axis.
    pub fn create_rotation_y(angle: f32) -> Self {
        Self::create_from_axis_angle(Vector3::UNIT_Y, angle)
    }

    /// The matrix that turns by `angle` radians around the z axis.
    pub fn create_rotation_z(angle: f32) -> Self {
        Self::create_from_axis_angle(Vector3::UNIT_Z, angle)
    }

    /// The matrix that turns by `angle` radians around the unit vector `axis`.
    pub fn create_from_axis_angle(axis: Vector3, angle: f32) -> Self {
        Self::create_from_quaternion(Quaternion::create_from_axis_angle(axis, angle))
    }

    /// The matrix that rolls around z, then pitches around x, then yaws around
    /// y, each angle in radians.
    pub fn create_from_yaw_pitch_roll(yaw: f32, pitch: f32, roll: f32) -> Self {
        Self::create_from_quaternion(Quaternion::create_from_yaw_pitch_roll(yaw, pitch, roll))
    }

    /// The matrix of the unit quaternion `rotation`.
    pub fn create_from_quaternion(rotation: Quaternion) -> Self {
        let Quaternion { x, y, z, w } = rotation;
        Self::from_rows([
            Vector4::new(
                1.0 - 2.0 * (y * y + z * z),
                2.0 * (x * y + z * w),
                2.0 * (x * z - y * w),
                0.0,
            ),
            Vector4::new(
                2.0 * (x * y - z * w),
                1.0 - 2.0 * (x * x + z * z),
                2.0 * (y * z + x * w),
                0.0,
            ),
            Vector4::new(
                2.0 * (x * z + y * w),
                2.0 * (y * z - x * w),
                1.0 - 2.0 * (x * x + y * y),
                0.0,
            ),
            Vector4::UNIT_W,
        ])
    }

    /// The translation, the first three values of the fourth row.
    pub const fn translation(self) -> Vector3 {
        Vector3::new(self.m41, self.m42, self.m43)
    }

    /// Whether this is [`Self::IDENTITY`].
    pub fn is_identity(self) -> bool {
        self == Self::IDENTITY
    }

    /// Whether every value is neither infinite nor NaN.
    pub fn is_finite(self) -> bool {
        self.to_array().into_iter().all(f32::is_finite)
    }

    /// The matrix with its rows as columns.
    pub const fn transpose(self) -> Self {
        let [x, y, z, w] = self.rows();
        Self::from_rows([
            Vector4::new(x.x, y.x, z.x, w.x),
            Vector4::new(x.y, y.y, z.y, w.y),
            Vector4::new(x.z, y.z, z.z, w.z),
            Vector4::new(x.w, y.w, z.w, w.w),
        ])
    }

    /// The determinant of the matrix.
    pub fn get_determinant(self) -> f32 {
        self.to_glam().determinant()
    }

    /// The matrix that undoes this one, or `None` when there is none.
    pub fn invert(self) -> Option<Self> {
        let determinant = self.get_determinant();
        (determinant != 0.0 && determinant.is_finite()).then(|| self.to_glam().inverse().to_script())
    }

    /// The scale, rotation and translation this matrix applies in that order,
    /// or `None` when it cannot be taken apart because it flattens space. A
    /// mirroring matrix gives a negative x scale.
    pub fn decompose(self) -> Option<(Vector3, Quaternion, Vector3)> {
        let determinant = self.get_determinant();
        if determinant == 0.0 || !determinant.is_finite() {
            return None;
        }
        let (scale, rotation, translation) = self.to_glam().to_scale_rotation_translation();
        Some((scale.to_script(), rotation.to_script(), translation.to_script()))
    }

    pub(crate) const fn rows(self) -> [Vector4; 4] {
        [
            Vector4::new(self.m11, self.m12, self.m13, self.m14),
            Vector4::new(self.m21, self.m22, self.m23, self.m24),
            Vector4::new(self.m31, self.m32, self.m33, self.m34),
            Vector4::new(self.m41, self.m42, self.m43, self.m44),
        ]
    }

    const fn from_rows([x, y, z, w]: [Vector4; 4]) -> Self {
        Self::from_array([
            x.x, x.y, x.z, x.w, y.x, y.y, y.z, y.w, z.x, z.y, z.z, z.w, w.x, w.y, w.z, w.w,
        ])
    }
}

impl Default for Matrix4x4 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// The transform `self` followed by `other`.
impl Mul for Matrix4x4 {
    type Output = Self;

    fn mul(self, other: Self) -> Self {
        Self::from_rows(self.rows().map(|row| row * other))
    }
}

/// The 2D transform in the x and y axes, leaving z alone.
impl From<Matrix3x2> for Matrix4x4 {
    fn from(matrix: Matrix3x2) -> Self {
        Self::from_rows([
            Vector4::new(matrix.m11, matrix.m12, 0.0, 0.0),
            Vector4::new(matrix.m21, matrix.m22, 0.0, 0.0),
            Vector4::UNIT_Z,
            Vector4::new(matrix.m31, matrix.m32, 0.0, 1.0),
        ])
    }
}

tuple_serde!(Matrix4x4, f32, 16);

#[cfg(test)]
#[path = "tests/matrix4x4.rs"]
mod tests;
