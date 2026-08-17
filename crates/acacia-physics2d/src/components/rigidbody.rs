//! `Rigidbody2D` and supporting component / value types.

use acacia_ecs::Component;
use glam::{BVec2, Vec2};
use serde::{Deserialize, Serialize};

/// Body type for a 2D rigid body. Matches spec section 3 line 105-111.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyType2D {
    #[default]
    Dynamic,
    Kinematic,
    Static,
}

/// Multi-world physics registry key. Default `WorldId2D(0)` is the engine's
/// implicit world. See spec deviation §5 in the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WorldId2D(pub u32);

/// Per-body render-rate interpolation toggle. Default `None` matches spec
/// behavior; `Interpolate` causes writeback to additionally publish the
/// previous frame's `GlobalTransform2D` into `PrevGlobalTransform2D` so the
/// renderer can lerp between ticks. Two variants intentionally — Unity's
/// `Extrapolate` is omitted because it overshoots collisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interpolation2D {
    #[default]
    None,
    Interpolate,
}

/// Spec section 9 line 596-599 public-facing force mode enum used by
/// `ForceBuffer2D::add(entity, force, mode)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForceMode2D {
    #[default]
    Force,
    Impulse,
}

/// Acacia 2D rigid body component. Spec section 3 plus three extension fields
/// (`world`, `interpolation`) — see plan deviations §5 and §7.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Component)]
pub struct Rigidbody2D {
    pub body_type: BodyType2D,
    pub gravity_scale: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub freeze_rotation: bool,
    pub freeze_position: BVec2,
    /// Enable continuous-collision detection on this body to prevent
    /// tunneling at high speed.
    pub ccd_enabled: bool,
    pub mass_override: Option<f32>,
    /// Which physics world this body lives in. Default `WorldId2D(0)`.
    #[serde(default)]
    pub world: WorldId2D,
    /// Render-rate interpolation mode. Default `None`.
    #[serde(default)]
    pub interpolation: Interpolation2D,
}

impl Default for Rigidbody2D {
    fn default() -> Self {
        Self {
            body_type: BodyType2D::Dynamic,
            gravity_scale: 1.0,
            linear_damping: 0.0,
            angular_damping: 0.05,
            freeze_rotation: false,
            freeze_position: BVec2::FALSE,
            ccd_enabled: false,
            mass_override: None,
            world: WorldId2D(0),
            interpolation: Interpolation2D::None,
        }
    }
}

/// Shadow component holding the previous frame's `GlobalTransform2D` for an
/// entity with a `Rigidbody2D`. Inserted unconditionally by sync. The renderer
/// reads this only when the body's `interpolation` is `Interpolate`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, Component)]
pub struct PrevGlobalTransform2D {
    pub position: Vec2,
    pub rotation: f32,
    pub scale: Vec2,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rigidbody_defaults_match_spec() {
        let rb = Rigidbody2D::default();
        assert_eq!(rb.body_type, BodyType2D::Dynamic);
        assert_eq!(rb.gravity_scale, 1.0);
        assert_eq!(rb.linear_damping, 0.0);
        assert_eq!(rb.angular_damping, 0.05);
        assert!(!rb.freeze_rotation);
        assert_eq!(rb.freeze_position, BVec2::FALSE);
        assert!(!rb.ccd_enabled);
        assert!(rb.mass_override.is_none());
        assert_eq!(rb.world, WorldId2D(0));
        assert_eq!(rb.interpolation, Interpolation2D::None);
    }

    #[test]
    fn body_type_default_is_dynamic() {
        assert_eq!(BodyType2D::default(), BodyType2D::Dynamic);
    }

    #[test]
    fn rigidbody_serde_round_trip() {
        let rb = Rigidbody2D {
            body_type: BodyType2D::Kinematic,
            gravity_scale: 0.5,
            linear_damping: 0.1,
            angular_damping: 0.2,
            freeze_rotation: true,
            freeze_position: BVec2::new(false, true),
            ccd_enabled: true,
            mass_override: Some(10.0),
            world: WorldId2D(7),
            interpolation: Interpolation2D::Interpolate,
        };
        let json = serde_json::to_string(&rb).unwrap();
        let decoded: Rigidbody2D = serde_json::from_str(&json).unwrap();
        assert_eq!(rb, decoded);
    }

    #[test]
    fn rigidbody_component_name() {
        assert_eq!(Rigidbody2D::name(), "Rigidbody2D");
    }

    #[test]
    fn body_type_serializes_lowercase() {
        let s = serde_json::to_string(&BodyType2D::Dynamic).unwrap();
        assert_eq!(s, "\"dynamic\"");
        let s = serde_json::to_string(&BodyType2D::Kinematic).unwrap();
        assert_eq!(s, "\"kinematic\"");
        let s = serde_json::to_string(&BodyType2D::Static).unwrap();
        assert_eq!(s, "\"static\"");
    }

    #[test]
    fn interpolation_serializes_lowercase() {
        let s = serde_json::to_string(&Interpolation2D::None).unwrap();
        assert_eq!(s, "\"none\"");
        let s = serde_json::to_string(&Interpolation2D::Interpolate).unwrap();
        assert_eq!(s, "\"interpolate\"");
    }

    #[test]
    fn world2d_id_serializes_as_transparent_int() {
        let s = serde_json::to_string(&WorldId2D(42)).unwrap();
        assert_eq!(s, "42");
    }
}
