use glam::{Quat, Vec3};
use serde::Serialize;

mod sealed {
    pub trait Sealed {}
    impl Sealed for f32 {}
    impl Sealed for glam::Vec3 {}
    impl Sealed for glam::Quat {}
}

/// Values supported by the canonical animation curve storage. Vector error is
/// Euclidean distance; quaternion error is the shortest rotation in radians.
pub trait CurveValue: sealed::Sealed + Copy + Serialize {
    const COMPONENTS: usize;
    fn components(self) -> [f32; 4];
    fn from_components(value: [f32; 4]) -> Option<Self>;
    fn error(self, other: Self) -> f64;
    fn valid(self) -> bool;
    fn preserves_arc(self, next: Self, decoded: Self, decoded_next: Self) -> bool;
}

impl CurveValue for f32 {
    const COMPONENTS: usize = 1;
    fn components(self) -> [f32; 4] {
        [self, 0.0, 0.0, 0.0]
    }
    fn from_components(value: [f32; 4]) -> Option<Self> {
        value[0].is_finite().then_some(value[0])
    }
    fn error(self, other: Self) -> f64 {
        (f64::from(self) - f64::from(other)).abs()
    }
    fn valid(self) -> bool {
        self.is_finite()
    }
    fn preserves_arc(self, _: Self, _: Self, _: Self) -> bool {
        true
    }
}

impl CurveValue for Vec3 {
    const COMPONENTS: usize = 3;
    fn components(self) -> [f32; 4] {
        [self.x, self.y, self.z, 0.0]
    }
    fn from_components(value: [f32; 4]) -> Option<Self> {
        let value = Self::new(value[0], value[1], value[2]);
        value.is_finite().then_some(value)
    }
    fn error(self, other: Self) -> f64 {
        (self.as_dvec3() - other.as_dvec3()).length()
    }
    fn valid(self) -> bool {
        self.is_finite()
    }
    fn preserves_arc(self, _: Self, _: Self, _: Self) -> bool {
        true
    }
}

impl CurveValue for Quat {
    const COMPONENTS: usize = 4;
    fn components(self) -> [f32; 4] {
        self.to_array()
    }
    fn from_components(value: [f32; 4]) -> Option<Self> {
        let value = Self::from_array(value);
        let length = value.length_squared();
        (value.is_finite() && (0.9..=1.1).contains(&length)).then(|| value.normalize())
    }
    fn error(self, other: Self) -> f64 {
        let a = self.as_dquat().normalize();
        let mut b = other.as_dquat().normalize();
        if a.dot(b) < 0.0 {
            b = -b;
        }
        // Chord distance is well-conditioned for rotations below acos's f32
        // resolution, and q/-q represent the same orientation.
        let chord = (a - b).length();
        4.0 * (chord * 0.5).clamp(0.0, 1.0).asin()
    }
    fn valid(self) -> bool {
        self.is_finite() && (self.length_squared() - 1.0).abs() <= 1e-4
    }
    fn preserves_arc(self, next: Self, decoded: Self, decoded_next: Self) -> bool {
        (self.length_squared() - 1.0).abs() <= 4.0 * f32::EPSILON
            && (next.length_squared() - 1.0).abs() <= 4.0 * f32::EPSILON
            && (self.dot(next) < 0.0) == (decoded.dot(decoded_next) < 0.0)
    }
}
