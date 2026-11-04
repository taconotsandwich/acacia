use glam::{Quat, Vec2, Vec3, Vec4};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TweenValueKind {
    Scalar,
    Vector2,
    Vector3,
    Vector4,
    Quaternion,
    Color,
}

impl TweenValueKind {
    pub(crate) fn byte_count(self) -> usize {
        match self {
            Self::Scalar => 4,
            Self::Vector2 => 8,
            Self::Vector3 => 12,
            Self::Vector4 | Self::Quaternion | Self::Color => 16,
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
    /// Samples may overshoot; target writes saturate before storing or dispatching.
    Color(Vec4),
}

impl TweenValue {
    #[inline(always)]
    pub fn components(self) -> [f32; 4] {
        match self {
            Self::F32(v) => [v, 0.0, 0.0, 0.0],
            Self::Vec2(v) => [v.x, v.y, 0.0, 0.0],
            Self::Vec3(v) => [v.x, v.y, v.z, 0.0],
            Self::Vec4(v) | Self::Color(v) => v.to_array(),
            Self::Quat(v) => v.to_array(),
        }
    }

    /// Per kind, with no array of components between the math and the result:
    /// reading back a whole array just written part by part stalls the CPU.
    #[inline(always)]
    pub fn interpolate(self, to: Self, progress: f32) -> Option<Self> {
        if !progress.is_finite() {
            return None;
        }
        // The endpoints may be finite even when their f32 difference is
        // not. Compute the intermediate in f64 before narrowing once.
        let t = f64::from(progress);
        #[inline(always)]
        fn mix(from: f32, to: f32, t: f64) -> f32 {
            let start = f64::from(from);
            (start + (f64::from(to) - start) * t) as f32
        }
        #[inline(always)]
        fn mix4(a: Vec4, b: Vec4, t: f64) -> Vec4 {
            Vec4::new(
                mix(a.x, b.x, t),
                mix(a.y, b.y, t),
                mix(a.z, b.z, t),
                mix(a.w, b.w, t),
            )
        }
        let value = match (self, to) {
            (Self::F32(a), Self::F32(b)) => Self::F32(mix(a, b, t)),
            (Self::Vec2(a), Self::Vec2(b)) => {
                Self::Vec2(Vec2::new(mix(a.x, b.x, t), mix(a.y, b.y, t)))
            }
            (Self::Vec3(a), Self::Vec3(b)) => Self::Vec3(Vec3::new(
                mix(a.x, b.x, t),
                mix(a.y, b.y, t),
                mix(a.z, b.z, t),
            )),
            (Self::Vec4(a), Self::Vec4(b)) => Self::Vec4(mix4(a, b, t)),
            (Self::Color(a), Self::Color(b)) => Self::Color(mix4(a, b, t)),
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
            Self::Color(_) => TweenValueKind::Color,
        }
    }

    /// Reject nonfinite values. Normalize every finite nonzero quaternion;
    /// scaling first avoids overflow and underflow in the length calculation.
    #[inline]
    pub fn validated(self) -> Option<Self> {
        match self {
            Self::F32(v) => v.is_finite().then_some(self),
            Self::Vec2(v) => v.is_finite().then_some(self),
            Self::Vec3(v) => v.is_finite().then_some(self),
            Self::Vec4(v) | Self::Color(v) => v.is_finite().then_some(self),
            Self::Quat(q) => Self::normalized(q),
        }
    }

    fn normalized(q: Quat) -> Option<Self> {
        if !q.is_finite() {
            return None;
        }
        let scale = Vec4::from_array(q.to_array()).abs().max_element();
        if scale == 0.0 {
            return None;
        }
        let q = Quat::from_array(q.to_array().map(|v| v / scale));
        Some(Self::Quat(q.normalize()))
    }

    pub fn from_components(kind: u8, components: [f32; 4]) -> Option<Self> {
        if kind == TweenValueKind::Color as u8 && !components.iter().all(|v| (0. ..=1.).contains(v))
        {
            return None;
        }
        Self::from_sample(kind, components)
    }

    #[inline(always)]
    pub(crate) fn from_sample(kind: u8, components: [f32; 4]) -> Option<Self> {
        if !components.iter().all(|v| v.is_finite()) {
            return None;
        }
        let [x, y, z, w] = components;
        Some(match kind {
            0 => Self::F32(x),
            1 => Self::Vec2(Vec2::new(x, y)),
            2 => Self::Vec3(Vec3::new(x, y, z)),
            3 => Self::Vec4(Vec4::new(x, y, z, w)),
            4 => return Self::Quat(Quat::from_xyzw(x, y, z, w)).validated(),
            5 => Self::Color(Vec4::new(x, y, z, w)),
            _ => return None,
        })
    }

    /// Rebuilds a value this kind already validated, without validating it again.
    #[inline]
    pub(crate) fn from_stored(kind: TweenValueKind, [x, y, z, w]: [f32; 4]) -> Self {
        match kind {
            TweenValueKind::Scalar => Self::F32(x),
            TweenValueKind::Vector2 => Self::Vec2(Vec2::new(x, y)),
            TweenValueKind::Vector3 => Self::Vec3(Vec3::new(x, y, z)),
            TweenValueKind::Vector4 => Self::Vec4(Vec4::new(x, y, z, w)),
            TweenValueKind::Quaternion => Self::Quat(Quat::from_xyzw(x, y, z, w)),
            TweenValueKind::Color => Self::Color(Vec4::new(x, y, z, w)),
        }
    }

    pub(crate) fn saturated(self) -> Self {
        match self {
            Self::Color(value) => Self::Color(value.clamp(Vec4::ZERO, Vec4::ONE)),
            value => value,
        }
    }

    pub(crate) fn adapter_value(self) -> Self {
        match self {
            Self::Color(value) => Self::Vec4(value),
            value => value,
        }
    }
}
