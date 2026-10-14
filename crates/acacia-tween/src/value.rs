use glam::{Quat, Vec2, Vec3, Vec4};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TweenValueKind {
    Scalar,
    Vector2,
    Vector3,
    Vector4,
    Quaternion,
}

impl TweenValueKind {
    pub(crate) fn byte_count(self) -> usize {
        match self {
            Self::Scalar => 4,
            Self::Vector2 => 8,
            Self::Vector3 => 12,
            Self::Vector4 | Self::Quaternion => 16,
        }
    }
}

/// A typed interpolation value shared by runtime targets and clip definitions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TweenValue {
    F32(f32),
    Vec2(Vec2),
    Vec3(Vec3),
    Vec4(Vec4),
    Quat(Quat),
}

impl TweenValue {
    pub fn components(self) -> [f32; 4] {
        match self {
            Self::F32(v) => [v, 0.0, 0.0, 0.0],
            Self::Vec2(v) => [v.x, v.y, 0.0, 0.0],
            Self::Vec3(v) => [v.x, v.y, v.z, 0.0],
            Self::Vec4(v) => v.to_array(),
            Self::Quat(v) => v.to_array(),
        }
    }

    pub fn interpolate(self, to: Self, progress: f32) -> Option<Self> {
        if self.kind() != to.kind() || !progress.is_finite() {
            return None;
        }
        let value = if let (Self::Quat(a), Self::Quat(b)) = (self, to) {
            Self::Quat(a.slerp(b, progress))
        } else {
            // The endpoints may be finite even when their f32 difference is
            // not. Compute the intermediate in f64 before narrowing once.
            let mut components = self.components();
            for (part, end) in components.iter_mut().zip(to.components()) {
                let start = f64::from(*part);
                *part = (start + (f64::from(end) - start) * f64::from(progress)) as f32;
            }
            Self::from_components(self.kind() as u8, components)?
        };
        value.validated()
    }

    pub fn kind(self) -> TweenValueKind {
        match self {
            Self::F32(_) => TweenValueKind::Scalar,
            Self::Vec2(_) => TweenValueKind::Vector2,
            Self::Vec3(_) => TweenValueKind::Vector3,
            Self::Vec4(_) => TweenValueKind::Vector4,
            Self::Quat(_) => TweenValueKind::Quaternion,
        }
    }

    /// Reject nonfinite values. Normalize every finite nonzero quaternion;
    /// scaling first avoids overflow and underflow in the length calculation.
    pub fn validated(self) -> Option<Self> {
        match self {
            Self::F32(v) if v.is_finite() => Some(self),
            Self::Vec2(v) if v.is_finite() => Some(self),
            Self::Vec3(v) if v.is_finite() => Some(self),
            Self::Vec4(v) if v.is_finite() => Some(self),
            Self::Quat(q) if q.is_finite() => {
                let scale = Vec4::from_array(q.to_array()).abs().max_element();
                if scale == 0.0 {
                    return None;
                }
                let q = Quat::from_array(q.to_array().map(|v| v / scale));
                Some(Self::Quat(q.normalize()))
            }
            _ => None,
        }
    }

    pub fn from_components(kind: u8, components: [f32; 4]) -> Option<Self> {
        if !components.iter().all(|v| v.is_finite()) {
            return None;
        }
        let [x, y, z, w] = components;
        let value = match kind {
            0 => Self::F32(x),
            1 => Self::Vec2(Vec2::new(x, y)),
            2 => Self::Vec3(Vec3::new(x, y, z)),
            3 => Self::Vec4(Vec4::new(x, y, z, w)),
            4 => Self::Quat(Quat::from_xyzw(x, y, z, w)),
            _ => return None,
        };
        value.validated()
    }
}
