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
        let value = match (self, to) {
            (Self::F32(a), Self::F32(b)) => Self::F32(a + (b - a) * progress),
            (Self::Vec2(a), Self::Vec2(b)) => Self::Vec2(a.lerp(b, progress)),
            (Self::Vec3(a), Self::Vec3(b)) => Self::Vec3(a.lerp(b, progress)),
            (Self::Vec4(a), Self::Vec4(b)) => Self::Vec4(a.lerp(b, progress)),
            (Self::Quat(a), Self::Quat(b)) => Self::Quat(a.slerp(b, progress)),
            _ => return None,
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
