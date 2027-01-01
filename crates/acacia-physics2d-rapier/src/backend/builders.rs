use acacia_core::engine::ToGlam;
use acacia_core::{BodyType, Vector2};
use acacia_physics_rapier::common::configure_joint_limits_and_motor;
use acacia_physics_rapier::dim2::{body_type_to_rapier, combine_rule, interaction_groups};
use acacia_physics2d::components::{Collider2D, ColliderShape2D, Joint2D, JointKind2D, Rigidbody2D};
use acacia_physics2d::engine::is_valid_edge;
use rapier2d::math::Vector;
use rapier2d::prelude::{
    Collider, ColliderBuilder, ColliderHandle, FixedJoint, GenericJoint, InteractionGroups, LockedAxes, PrismaticJoint,
    RevoluteJoint, RigidBody, RigidBodyBuilder, RigidBodyHandle, RopeJoint, SharedShape, SpringJoint,
};

use super::RapierBackend2D;

pub(super) fn build_rapier_body(rb: &Rigidbody2D, pose: rapier2d::math::Pose) -> RigidBody {
    let mut builder = match rb.body_type() {
        BodyType::Dynamic => RigidBodyBuilder::dynamic(),
        BodyType::Kinematic => RigidBodyBuilder::kinematic_position_based(),
        _ => RigidBodyBuilder::fixed(),
    };
    builder = builder
        .pose(pose)
        .gravity_scale(rb.gravity_scale())
        .linear_damping(rb.linear_damping())
        .angular_damping(rb.angular_damping())
        .enabled_translations(!rb.freeze_position().x, !rb.freeze_position().y)
        .ccd_enabled(rb.ccd_enabled());
    if rb.freeze_rotation() {
        builder = builder.lock_rotations();
    }
    builder.build()
}

/// Whether the sync has nothing to write to `body`: it stands at `pose` and
/// holds what `rb` asks for. A body that matches is left unborrowed, since
/// Rapier goes over every mutably borrowed body again in its next step. Both
/// planar rotation locks count, because the sync sets them on its first write.
pub(super) fn body_matches(body: &RigidBody, rb: &Rigidbody2D, pose: &rapier2d::math::Pose) -> bool {
    let locked = body.locked_axes();
    body.position() == pose
        && body.next_position() == pose
        && body.body_type() == body_type_to_rapier(rb.body_type())
        && body.gravity_scale() == rb.gravity_scale()
        && body.linear_damping() == rb.linear_damping()
        && body.angular_damping() == rb.angular_damping()
        && locked.contains(LockedAxes::TRANSLATION_LOCKED_X) == rb.freeze_position().x
        && locked.contains(LockedAxes::TRANSLATION_LOCKED_Y) == rb.freeze_position().y
        && locked.contains(LockedAxes::ROTATION_LOCKED_X | LockedAxes::ROTATION_LOCKED_Y)
        && locked.contains(LockedAxes::ROTATION_LOCKED_Z) == rb.freeze_rotation()
        && body.is_ccd_enabled() == rb.ccd_enabled()
}

/// The rapier shape for `shape`. Colliders and shape queries both build their
/// shape here, so a query sees the same geometry a collider of that shape has.
/// `None`, after a `tracing::warn!`, for a shape rapier cannot represent.
pub(super) fn build_rapier_shape(shape: &ColliderShape2D) -> Option<SharedShape> {
    match shape {
        ColliderShape2D::Circle { radius, .. } => Some(SharedShape::ball(*radius)),
        ColliderShape2D::Box { half_extents, .. } => Some(SharedShape::cuboid(half_extents.x, half_extents.y)),
        ColliderShape2D::Capsule {
            half_height, radius, ..
        } => Some(SharedShape::capsule_y(*half_height, *radius)),
        ColliderShape2D::Polygon { vertices, .. } => polygon_shape(vertices),
        ColliderShape2D::Edge { points, .. } => edge_shape(points),
        _ => {
            tracing::warn!("ColliderShape2D variant has no rapier shape, skipping shape");
            None
        }
    }
}

pub(super) fn build_rapier_collider(collider: &Collider2D) -> Option<Collider> {
    let shape = build_rapier_shape(collider.shape())?;
    let builder = ColliderBuilder::new(shape)
        .sensor(collider.is_trigger())
        .density(collider.density())
        .contact_skin(collider.contact_skin())
        .translation(acacia_physics_rapier::dim2::vec2_to_rapier(collider.offset()))
        .friction(collider.friction())
        .restitution(collider.restitution())
        .friction_combine_rule(combine_rule(collider.friction_combine()))
        .restitution_combine_rule(combine_rule(collider.restitution_combine()))
        .collision_groups(compute_interaction_groups(Some(collider)));
    Some(builder.build())
}

/// Collision groups for `collider`; `None` gives the default filter's groups.
pub(super) fn compute_interaction_groups(collider: Option<&Collider2D>) -> InteractionGroups {
    interaction_groups(collider)
}

pub(super) fn apply_mass_override(mass_override: Option<f32>, body_handle: RigidBodyHandle, pw: &mut RapierBackend2D) {
    let Some(desired) = mass_override else {
        return;
    };
    let collider_handles: Vec<ColliderHandle> = pw
        .core
        .rigid_body_set
        .get(body_handle)
        .map(|b| b.colliders().to_vec())
        .unwrap_or_default();
    for ch in &collider_handles {
        if let Some(col) = pw.core.collider_set.get_mut(*ch) {
            col.set_density(0.0);
        }
    }
    if let Some(body) = pw.core.rigid_body_set.get_mut(body_handle) {
        body.recompute_mass_properties_from_colliders(&pw.core.collider_set);
        body.set_additional_mass(desired.max(0.0), false);
    }
}

pub(crate) fn build_rapier_joint_2d(joint: &Joint2D) -> GenericJoint {
    let anchor_a = acacia_physics_rapier::dim2::vec2_to_rapier(joint.anchor_a());
    let anchor_b = acacia_physics_rapier::dim2::vec2_to_rapier(joint.anchor_b());

    match joint.kind() {
        JointKind2D::Fixed => fixed_joint(anchor_a, anchor_b),
        JointKind2D::Revolute { limits, motor, .. } => {
            let mut j = RevoluteJoint::new();
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            configure_joint_limits_and_motor(
                &mut j,
                limits,
                motor,
                |j, l| {
                    j.set_limits(l);
                },
                |j, p, v, s, d| {
                    j.set_motor(p, v, s, d);
                },
                |j, f| {
                    j.set_motor_max_force(f);
                },
            );
            j.data
        }
        JointKind2D::Prismatic {
            axis, limits, motor, ..
        } => {
            let mut j = PrismaticJoint::new(acacia_physics_rapier::dim2::vec2_to_rapier(*axis));
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            configure_joint_limits_and_motor(
                &mut j,
                limits,
                motor,
                |j, l| {
                    j.set_limits(l);
                },
                |j, p, v, s, d| {
                    j.set_motor(p, v, s, d);
                },
                |j, f| {
                    j.set_motor_max_force(f);
                },
            );
            j.data
        }
        JointKind2D::Distance { max_distance, .. } => {
            let mut j = RopeJoint::new(*max_distance);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data
        }
        JointKind2D::Spring {
            rest_length,
            stiffness,
            damping,
            ..
        } => {
            let mut j = SpringJoint::new(*rest_length, *stiffness, *damping);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data
        }
        // A kind this backend does not know locks the bodies together, as the
        // default `Fixed` kind does.
        _ => fixed_joint(anchor_a, anchor_b),
    }
}

fn fixed_joint(anchor_a: Vector, anchor_b: Vector) -> GenericJoint {
    let mut j = FixedJoint::new();
    j.set_local_anchor1(anchor_a);
    j.set_local_anchor2(anchor_b);
    j.data
}

fn edge_shape(points: &[Vector2]) -> Option<SharedShape> {
    if !is_valid_edge(points) {
        tracing::warn!("ColliderShape2D::Edge needs at least two finite points, skipping shape");
        return None;
    }
    let points = points
        .iter()
        .map(|v| acacia_physics_rapier::dim2::vec2_to_rapier(*v))
        .collect();
    Some(SharedShape::polyline(points, None))
}

fn polygon_shape(vertices: &[Vector2]) -> Option<SharedShape> {
    if vertices.len() < 3 || !vertices.iter().all(|v| v.is_finite()) {
        tracing::warn!("ColliderShape2D::Polygon needs at least three finite vertices, skipping shape");
        return None;
    }
    if polygon_self_intersects(vertices) {
        tracing::warn!("ColliderShape2D::Polygon outline intersects itself, skipping shape");
        return None;
    }
    let area = polygon_signed_area_x2(vertices);
    if area == 0.0 {
        tracing::warn!("ColliderShape2D::Polygon outline has no area, skipping shape");
        return None;
    }
    let mut points: Vec<_> = vertices
        .iter()
        .map(|v| acacia_physics_rapier::dim2::vec2_to_rapier(*v))
        .collect();
    if area < 0.0 {
        points.reverse();
    }
    if polygon_is_convex(vertices, area) {
        let built = SharedShape::convex_polyline(points);
        if built.is_none() {
            tracing::warn!("ColliderShape2D::Polygon rejected by rapier (degenerate outline), skipping shape");
        }
        return built;
    }
    let count = vertices.len() as u32;
    let indices: Vec<[u32; 2]> = (0..count).map(|i| [i, (i + 1) % count]).collect();
    let parameters = rapier2d::parry::transformation::vhacd::VHACDParameters {
        concavity: 0.0,
        ..Default::default()
    };
    Some(SharedShape::convex_decomposition_with_params(
        &points,
        &indices,
        &parameters,
    ))
}

fn polygon_signed_area_x2(vertices: &[Vector2]) -> f64 {
    let n = vertices.len();
    (0..n)
        .map(|i| {
            vertices[i]
                .to_glam()
                .as_dvec2()
                .perp_dot(vertices[(i + 1) % n].to_glam().as_dvec2())
        })
        .sum()
}

fn polygon_is_convex(vertices: &[Vector2], area: f64) -> bool {
    let n = vertices.len();
    let ccw = area.is_sign_positive();
    (0..n).all(|i| {
        let a = vertices[i].to_glam().as_dvec2();
        let b = vertices[(i + 1) % n].to_glam().as_dvec2();
        let c = vertices[(i + 2) % n].to_glam().as_dvec2();
        let cross = (b - a).perp_dot(c - b);
        if ccw { cross >= 0.0 } else { cross <= 0.0 }
    })
}

fn polygon_self_intersects(vertices: &[Vector2]) -> bool {
    let n = vertices.len();
    (0..n).any(|i| {
        ((i + 2)..n).any(|j| {
            if i == 0 && j == n - 1 {
                return false;
            }
            segments_intersect(vertices[i], vertices[(i + 1) % n], vertices[j], vertices[(j + 1) % n])
        })
    })
}

fn segments_intersect(p1: Vector2, p2: Vector2, q1: Vector2, q2: Vector2) -> bool {
    let pd1 = p1.to_glam().as_dvec2();
    let pd2 = p2.to_glam().as_dvec2();
    let qd1 = q1.to_glam().as_dvec2();
    let qd2 = q2.to_glam().as_dvec2();
    let d1 = (pd2 - pd1).perp_dot(qd1 - pd1);
    let d2 = (pd2 - pd1).perp_dot(qd2 - pd1);
    let d3 = (qd2 - qd1).perp_dot(pd1 - qd1);
    let d4 = (qd2 - qd1).perp_dot(pd2 - qd1);
    if d1 * d2 < 0.0 && d3 * d4 < 0.0 {
        return true;
    }
    (d1 == 0.0 && on_segment(p1, p2, q1))
        || (d2 == 0.0 && on_segment(p1, p2, q2))
        || (d3 == 0.0 && on_segment(q1, q2, p1))
        || (d4 == 0.0 && on_segment(q1, q2, p2))
}

fn on_segment(a: Vector2, b: Vector2, p: Vector2) -> bool {
    p.to_glam().cmpge(a.min(b).to_glam()).all() && p.to_glam().cmple(a.max(b).to_glam()).all()
}
