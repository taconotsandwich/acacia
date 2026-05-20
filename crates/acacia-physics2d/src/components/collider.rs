//! `Collider2D` shape enum and `ColliderProps2D` companion component.

use acacia_ecs::Component;
use glam::Vec2;
use serde::{Deserialize, Serialize};

/// Slice A supports Circle and Box. Capsule / Polygon / Edge are deferred to
/// slice B; the node descriptor accepts those shape strings and skips
/// insertion with a `tracing::warn!`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Component)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum Collider2D {
    Circle { radius: f32 },
    Box { half_extents: Vec2 },
}

impl Collider2D {
    pub fn circle(radius: f32) -> Self {
        Self::Circle { radius }
    }
    pub fn rect(half_extents: Vec2) -> Self {
        Self::Box { half_extents }
    }
}

/// Per-collider properties. `material` (spec section 4 line 199) is deferred
/// to slice B — the loader silently ignores the TOML key.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Component)]
pub struct ColliderProps2D {
    pub offset: Vec2,
    pub is_trigger: bool,
    pub density: f32,
    pub contact_skin: f32,
}

impl Default for ColliderProps2D {
    fn default() -> Self {
        Self {
            offset: Vec2::ZERO,
            is_trigger: false,
            density: 1.0,
            contact_skin: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collider_constructors() {
        assert!(
            matches!(Collider2D::circle(1.5), Collider2D::Circle { radius } if (radius - 1.5).abs() < f32::EPSILON)
        );
        assert!(
            matches!(Collider2D::rect(Vec2::new(2.0, 3.0)), Collider2D::Box { half_extents } if half_extents == Vec2::new(2.0, 3.0))
        );
    }

    #[test]
    fn collider_props_defaults() {
        let p = ColliderProps2D::default();
        assert_eq!(p.offset, Vec2::ZERO);
        assert!(!p.is_trigger);
        assert_eq!(p.density, 1.0);
        assert_eq!(p.contact_skin, 0.0);
    }

    #[test]
    fn collider_serde_round_trip() {
        let cases = vec![
            Collider2D::circle(0.5),
            Collider2D::rect(Vec2::new(1.0, 2.0)),
        ];
        for c in cases {
            let v = toml::Value::try_from(c).expect("serialize");
            let back: Collider2D = v.try_into().expect("deserialize");
            assert_eq!(c, back);
        }
    }

    #[test]
    fn collider_props_serde_round_trip() {
        let p = ColliderProps2D {
            offset: Vec2::new(1.0, 2.0),
            is_trigger: true,
            density: 2.5,
            contact_skin: 0.01,
        };
        let v = toml::Value::try_from(p).expect("serialize");
        let back: ColliderProps2D = v.try_into().expect("deserialize");
        assert_eq!(p, back);
    }

    #[test]
    fn collider_serde_uses_shape_tag() {
        let s = serde_json::to_string(&Collider2D::circle(0.5)).unwrap();
        assert!(s.contains("\"shape\":\"circle\""));
        let s = serde_json::to_string(&Collider2D::rect(Vec2::new(1.0, 2.0))).unwrap();
        assert!(s.contains("\"shape\":\"box\""));
    }

    #[test]
    fn collider_component_name() {
        assert_eq!(Collider2D::name(), "Collider2D");
    }

    #[test]
    fn collider_props_component_name() {
        assert_eq!(ColliderProps2D::name(), "ColliderProps2D");
    }
}
