use core::ops::Mul;

use crate::Vector2;
use crate::tuple_serde::tuple_serde;

/// A 2D transform: a 2x2 part and a translation, the twin of
/// `System.Numerics.Matrix3x2`.
///
/// Vectors are rows and multiply from the left, so `a * b` applies `a` first
/// and then `b`, and the translation is the third row. The fields lie in
/// memory row by row. The default is [`Self::IDENTITY`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix3x2 {
    pub m11: f32,
    pub m12: f32,
    pub m21: f32,
    pub m22: f32,
    pub m31: f32,
    pub m32: f32,
}

impl Matrix3x2 {
    /// The matrix that changes nothing.
    pub const IDENTITY: Self = Self::from_array([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// The matrix of six values, row by row.
    pub const fn from_array([m11, m12, m21, m22, m31, m32]: [f32; 6]) -> Self {
        Self {
            m11,
            m12,
            m21,
            m22,
            m31,
            m32,
        }
    }

    /// The six values, row by row.
    pub const fn to_array(self) -> [f32; 6] {
        [self.m11, self.m12, self.m21, self.m22, self.m31, self.m32]
    }

    /// The matrix that moves by `position`.
    pub const fn create_translation(position: Vector2) -> Self {
        Self::from_array([1.0, 0.0, 0.0, 1.0, position.x, position.y])
    }

    /// The matrix that scales each axis by the component of `scales`.
    pub const fn create_scale(scales: Vector2) -> Self {
        Self::from_array([scales.x, 0.0, 0.0, scales.y, 0.0, 0.0])
    }

    /// The matrix that turns counterclockwise by `angle` radians.
    pub fn create_rotation(angle: f32) -> Self {
        let (sin, cos) = libm::sincosf(angle);
        Self::from_array([cos, sin, -sin, cos, 0.0, 0.0])
    }

    /// The translation, the third row.
    pub const fn translation(self) -> Vector2 {
        Vector2::new(self.m31, self.m32)
    }

    /// Whether this is [`Self::IDENTITY`].
    pub fn is_identity(self) -> bool {
        self == Self::IDENTITY
    }

    /// Whether every value is neither infinite nor NaN.
    pub fn is_finite(self) -> bool {
        self.to_array().into_iter().all(f32::is_finite)
    }

    /// The determinant of the matrix.
    pub fn get_determinant(self) -> f32 {
        self.m11 * self.m22 - self.m21 * self.m12
    }

    /// The matrix that undoes this one, or `None` when there is none.
    pub fn invert(self) -> Option<Self> {
        let determinant = self.get_determinant();
        if determinant == 0.0 || !determinant.is_finite() {
            return None;
        }
        let scale = 1.0 / determinant;
        let linear = Self::from_array([
            self.m22 * scale,
            -self.m12 * scale,
            -self.m21 * scale,
            self.m11 * scale,
            0.0,
            0.0,
        ]);
        let Vector2 { x, y } = -self.translation().transform(linear);
        Some(Self {
            m31: x,
            m32: y,
            ..linear
        })
    }
}

impl Default for Matrix3x2 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// The transform `self` followed by `other`.
impl Mul for Matrix3x2 {
    type Output = Self;

    fn mul(self, other: Self) -> Self {
        let x = Vector2::new(self.m11, self.m12).transform_normal(other);
        let y = Vector2::new(self.m21, self.m22).transform_normal(other);
        let translation = self.translation().transform(other);
        Self::from_array([x.x, x.y, y.x, y.y, translation.x, translation.y])
    }
}

tuple_serde!(Matrix3x2, f32, 6);

#[cfg(test)]
#[path = "tests/matrix3x2.rs"]
mod tests;
