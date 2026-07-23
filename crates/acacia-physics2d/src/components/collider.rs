//! `Collider2D` shape enum and `ColliderProps2D` companion component.

use acacia_ecs::Component;
use glam::Vec2;
use serde::{Deserialize, Serialize};

use super::material::PhysicsMaterial2D;

/// 2D collider shape.
///
/// Variants:
/// * `Circle { radius }` — round disc.
/// * `Box { half_extents }` — axis-aligned rectangle.
/// * `Capsule { half_height, radius }` — capsule whose axis is the local
///   **Y** axis (`SharedShape::capsule_y` semantics in rapier2d 0.32). The
///   total length is `2 * half_height + 2 * radius`.
/// * `Polygon { vertices }` — **convex** polygon. Vertices must be supplied
///   in counter-clockwise order and form a convex polyline; non-convex input
///   is rejected by rapier (the shape build returns `None` and the collider
///   is skipped with a `tracing::warn!`). Concave decomposition is out of
///   scope for slice B.
/// * `Edge { a, b }` — infinitely thin line segment between two points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum Collider2D {
    Circle { radius: f32 },
    Box { half_extents: Vec2 },
    Capsule { half_height: f32, radius: f32 },
    Polygon { vertices: Vec<Vec2> },
    Edge { a: Vec2, b: Vec2 },
}

impl Collider2D {
    pub fn circle(radius: f32) -> Self {
        Self::Circle { radius }
    }
    pub fn rect(half_extents: Vec2) -> Self {
        Self::Box { half_extents }
    }
    /// Construct a vertical (local-Y axis) capsule. `half_height` is half the
    /// straight section; the capsule's total extent along Y is
    /// `2 * half_height + 2 * radius`.
    pub fn capsule(half_height: f32, radius: f32) -> Self {
        Self::Capsule {
            half_height,
            radius,
        }
    }
    /// Construct a convex polygon collider. Caller must supply vertices in
    /// counter-clockwise order and ensure the shape is convex; non-convex
    /// input is rejected at the rapier layer and the collider is skipped.
    pub fn polygon(vertices: Vec<Vec2>) -> Self {
        Self::Polygon { vertices }
    }
    /// Construct an edge (line segment) collider between two endpoints.
    pub fn edge(a: Vec2, b: Vec2) -> Self {
        Self::Edge { a, b }
    }
}

/// Per-collider properties. `material` carries friction / restitution / combine
/// rules — see `PhysicsMaterial2D`. When the field is at its `Default`, the
/// rapier defaults for friction and restitution apply (0.5 / 0.0).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Component)]
pub struct ColliderProps2D {
    pub offset: Vec2,
    pub is_trigger: bool,
    pub material: PhysicsMaterial2D,
    pub density: f32,
    pub contact_skin: f32,
}

impl Default for ColliderProps2D {
    fn default() -> Self {
        Self {
            offset: Vec2::ZERO,
            is_trigger: false,
            material: PhysicsMaterial2D::default(),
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
    fn collider_2d_capsule_constructor() {
        assert!(matches!(
            Collider2D::capsule(0.5, 0.25),
            Collider2D::Capsule { half_height, radius }
                if (half_height - 0.5).abs() < f32::EPSILON
                    && (radius - 0.25).abs() < f32::EPSILON
        ));
    }

    #[test]
    fn collider_2d_polygon_constructor() {
        let verts = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(0.0, 1.0),
        ];
        let c = Collider2D::polygon(verts.clone());
        assert!(matches!(c, Collider2D::Polygon { vertices } if vertices == verts));
    }

    #[test]
    fn collider_2d_edge_constructor() {
        let a = Vec2::new(-1.0, 0.0);
        let b = Vec2::new(1.0, 0.0);
        assert!(matches!(
            Collider2D::edge(a, b),
            Collider2D::Edge { a: pa, b: pb } if pa == a && pb == b
        ));
    }

    #[test]
    fn collider_props_defaults() {
        let p = ColliderProps2D::default();
        assert_eq!(p.offset, Vec2::ZERO);
        assert!(!p.is_trigger);
        assert_eq!(p.material, PhysicsMaterial2D::default());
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
            let v = acacia_binary::to_value(&c).expect("serialize");
            let back: Collider2D = acacia_binary::from_value(v).expect("deserialize");
            assert_eq!(c, back);
        }
    }

    #[test]
    fn collider_2d_serde_round_trip_extended() {
        let cases = vec![
            Collider2D::circle(0.5),
            Collider2D::rect(Vec2::new(1.0, 2.0)),
            Collider2D::capsule(0.4, 0.2),
            Collider2D::polygon(vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(1.0, 0.0),
                Vec2::new(0.0, 1.0),
            ]),
            Collider2D::edge(Vec2::new(-1.0, 0.0), Vec2::new(1.0, 0.0)),
        ];
        for c in cases {
            let v = acacia_binary::to_value(&c).expect("serialize");
            let back: Collider2D = acacia_binary::from_value(v).expect("deserialize");
            assert_eq!(c, back);
        }
    }

    #[test]
    fn collider_props_serde_round_trip() {
        let p = ColliderProps2D {
            offset: Vec2::new(1.0, 2.0),
            is_trigger: true,
            material: PhysicsMaterial2D {
                friction: 0.7,
                restitution: 0.4,
                friction_combine: super::super::material::CombineMode2D::Maximum,
                restitution_combine: super::super::material::CombineMode2D::Multiply,
            },
            density: 2.5,
            contact_skin: 0.01,
        };
        let v = acacia_binary::to_value(p).expect("serialize");
        let back: ColliderProps2D = acacia_binary::from_value(v).expect("deserialize");
        assert_eq!(p, back);
    }

    #[test]
    fn collider_serde_uses_shape_tag() {
        let s = serde_json::to_string(&Collider2D::circle(0.5)).unwrap();
        assert!(s.contains("\"shape\":\"circle\""));
        let s = serde_json::to_string(&Collider2D::rect(Vec2::new(1.0, 2.0))).unwrap();
        assert!(s.contains("\"shape\":\"box\""));
        let s = serde_json::to_string(&Collider2D::capsule(0.5, 0.25)).unwrap();
        assert!(s.contains("\"shape\":\"capsule\""));
        let s = serde_json::to_string(&Collider2D::polygon(vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 1.0),
        ]))
        .unwrap();
        assert!(s.contains("\"shape\":\"polygon\""));
        let s = serde_json::to_string(&Collider2D::edge(Vec2::ZERO, Vec2::ONE)).unwrap();
        assert!(s.contains("\"shape\":\"edge\""));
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
