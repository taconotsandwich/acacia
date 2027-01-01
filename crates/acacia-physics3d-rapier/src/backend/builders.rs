use acacia_core::{BodyType, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_physics_rapier::common::configure_joint_limits_and_motor;
use acacia_physics_rapier::dim3::{body_type_to_rapier, interaction_groups, isometry_to_rapier, vec3_to_rapier};
use acacia_physics3d::{Collider3D, ColliderShape3D, Joint3D, JointKind3D, PhysicsSettings3D, Rigidbody3D};
use rapier3d::prelude::*;
use smallvec::SmallVec;

use super::RapierBackend3D;

pub(super) fn apply_mass_override(
    mass_override: Option<f32>,
    body_handle: RigidBodyHandle,
    backend: &mut RapierBackend3D,
) {
    let Some(desired_mass) = mass_override else {
        return;
    };

    let collider_handles: SmallVec<[ColliderHandle; 4]> = backend
        .core
        .rigid_body_set
        .get(body_handle)
        .map(|b| b.colliders().iter().copied().collect())
        .unwrap_or_default();

    let desired_mass = desired_mass.max(0.0);
    let mut mass_properties = collider_handles
        .iter()
        .filter_map(|handle| {
            let collider = backend.core.collider_set.get(*handle)?;
            let pose = collider.position_wrt_parent()?;
            Some(collider.shape().mass_properties(1.0).transform_by(pose))
        })
        .reduce(|a, b| a + b);
    if let Some(properties) = &mut mass_properties {
        properties.set_mass(desired_mass, true);
    }

    for ch in &collider_handles {
        if let Some(col) = backend.core.collider_set.get_mut(*ch) {
            col.set_density(0.0);
        }
    }

    if let Some(body) = backend.core.rigid_body_set.get_mut(body_handle) {
        if let Some(properties) = mass_properties {
            body.set_additional_mass_properties(properties, false);
        } else {
            body.set_additional_mass(desired_mass, false);
        }
        body.recompute_mass_properties_from_colliders(&backend.core.collider_set);
    }
}

pub(super) fn body_matches(body: &RigidBody, rb: &Rigidbody3D, pose: &Pose) -> bool {
    let locked = body.locked_axes();
    body.position() == pose
        && body.next_position() == pose
        && body.body_type() == body_type_to_rapier(rb.body_type())
        && body.gravity_scale() == rb.gravity_scale()
        && body.linear_damping() == rb.linear_damping()
        && body.angular_damping() == rb.angular_damping()
        && locked.contains(LockedAxes::TRANSLATION_LOCKED_X) == rb.freeze_position().x
        && locked.contains(LockedAxes::TRANSLATION_LOCKED_Y) == rb.freeze_position().y
        && locked.contains(LockedAxes::TRANSLATION_LOCKED_Z) == rb.freeze_position().z
        && locked.contains(LockedAxes::ROTATION_LOCKED_X) == rb.freeze_rotation().x
        && locked.contains(LockedAxes::ROTATION_LOCKED_Y) == rb.freeze_rotation().y
        && locked.contains(LockedAxes::ROTATION_LOCKED_Z) == rb.freeze_rotation().z
        && body.is_ccd_enabled() == rb.ccd_enabled()
}

pub fn build_rapier_body(rb: &Rigidbody3D, transform: &WorldTransform3D, config: &PhysicsSettings3D) -> RigidBody {
    let builder = match rb.body_type() {
        BodyType::Dynamic => RigidBodyBuilder::dynamic(),
        BodyType::Kinematic => RigidBodyBuilder::kinematic_position_based(),
        _ => RigidBodyBuilder::fixed(),
    };

    let iso = isometry_to_rapier(transform.position(), transform.rotation());
    let mut body = builder
        .pose(iso)
        .gravity_scale(rb.gravity_scale())
        .linear_damping(rb.linear_damping())
        .angular_damping(rb.angular_damping())
        .enabled_translations(
            !rb.freeze_position().x,
            !rb.freeze_position().y,
            !rb.freeze_position().z,
        )
        .enabled_rotations(
            !rb.freeze_rotation().x,
            !rb.freeze_rotation().y,
            !rb.freeze_rotation().z,
        )
        .ccd_enabled(rb.ccd_enabled())
        .build();

    body.activation_mut().normalized_linear_threshold = config.linear_sleep_threshold;
    body.activation_mut().angular_threshold = config.angular_sleep_threshold;
    body
}

/// The ball a collider or query falls back to when its shape has no Rapier
/// shape: a convex hull or trimesh Rapier rejects, or a shape this backend
/// does not know.
fn fallback_shape() -> SharedShape {
    SharedShape::ball(0.5)
}

/// The Rapier shape for `shape`. Colliders and shape queries both build their
/// shape here, so a query sees the geometry a collider of that shape has.
/// `force_convex_decomposition` splits a mesh into convex parts instead of
/// keeping it a trimesh.
pub(super) fn shared_shape(shape: &ColliderShape3D, force_convex_decomposition: bool) -> SharedShape {
    match shape {
        ColliderShape3D::Sphere { radius, .. } => SharedShape::ball(*radius),
        ColliderShape3D::Box { half_extents, .. } => {
            SharedShape::cuboid(half_extents.x, half_extents.y, half_extents.z)
        }
        ColliderShape3D::Capsule {
            half_height, radius, ..
        } => SharedShape::capsule_y(*half_height, *radius),
        ColliderShape3D::Cylinder {
            half_height, radius, ..
        } => SharedShape::cylinder(*half_height, *radius),
        ColliderShape3D::Cone {
            half_height, radius, ..
        } => SharedShape::cone(*half_height, *radius),
        ColliderShape3D::ConvexHull { points, .. } => {
            let rapier_points: Vec<Vector> = points.iter().map(|p| vec3_to_rapier(*p)).collect();
            SharedShape::convex_hull(&rapier_points).unwrap_or_else(fallback_shape)
        }
        ColliderShape3D::Mesh { vertices, indices, .. } => {
            let rapier_verts: Vec<Vector> = vertices.iter().map(|v| vec3_to_rapier(*v)).collect();
            if force_convex_decomposition {
                SharedShape::convex_decomposition(&rapier_verts, indices)
            } else {
                SharedShape::trimesh(rapier_verts, indices.clone()).unwrap_or_else(|_| fallback_shape())
            }
        }
        ColliderShape3D::Heightfield { heights, scale, .. } => {
            let nrows = heights.len();
            let ncols = if nrows > 0 { heights[0].len() } else { 0 };
            let flat: Vec<f32> = heights.iter().flat_map(|row| row.iter().copied()).collect();
            SharedShape::heightfield(Array2::new(nrows, ncols, flat), vec3_to_rapier(*scale))
        }
        _ => {
            tracing::warn!("ColliderShape3D variant has no rapier shape, using a ball of radius 0.5");
            fallback_shape()
        }
    }
}

pub fn build_rapier_collider(collider: &Collider3D) -> Collider {
    build_rapier_collider_inner(collider, collider.offset(), false)
}

/// The Rapier collider for `collider`, placed at `offset` from its body.
pub(super) fn build_rapier_collider_inner(
    collider: &Collider3D,
    offset: Vector3,
    force_convex_decomposition: bool,
) -> Collider {
    ColliderBuilder::new(shared_shape(collider.shape(), force_convex_decomposition))
        .sensor(collider.is_trigger())
        .density(collider.density())
        .friction(collider.friction())
        .restitution(collider.restitution())
        .contact_skin(collider.contact_skin())
        .translation(vec3_to_rapier(offset))
        .collision_groups(collider_interaction_groups(Some(collider)))
        .build()
}

/// The Rapier joint for `joint`.
pub fn build_rapier_joint(joint: &Joint3D) -> GenericJoint {
    let anchor_a = vec3_to_rapier(joint.anchor_a());
    let anchor_b = vec3_to_rapier(joint.anchor_b());

    match joint.kind() {
        JointKind3D::Revolute {
            axis, limits, motor, ..
        } => {
            let mut j = RevoluteJoint::new(vec3_to_rapier(*axis));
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
        JointKind3D::Prismatic {
            axis, limits, motor, ..
        } => {
            let mut j = PrismaticJoint::new(vec3_to_rapier(*axis));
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
        JointKind3D::Spherical {
            swing_limit,
            twist_limits,
            ..
        } => {
            let mut j = SphericalJoint::new();
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            if let Some(limit) = swing_limit {
                j.data.set_limits(JointAxis::AngY, [-*limit, *limit]);
                j.data.set_limits(JointAxis::AngZ, [-*limit, *limit]);
            }
            if let Some((min, max)) = twist_limits {
                j.data.set_limits(JointAxis::AngX, [*min, *max]);
            }
            j.data
        }
        JointKind3D::Rope {
            min_distance,
            max_distance,
            ..
        } => {
            let mut j = RopeJoint::new(*max_distance);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data.set_limits(JointAxis::LinX, [*min_distance, *max_distance]);
            j.data
        }
        JointKind3D::Spring {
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
        // Fixed, the default kind, and any kind this backend does not know
        // lock every axis.
        _ => GenericJointBuilder::new(JointAxesMask::LOCKED_FIXED_AXES)
            .local_anchor1(anchor_a)
            .local_anchor2(anchor_b)
            .build(),
    }
}

/// Collision groups for `collider`; `None` gives the default filter's groups.
pub(super) fn collider_interaction_groups(collider: Option<&Collider3D>) -> InteractionGroups {
    interaction_groups(collider)
}

#[cfg(kani)]
#[path = "../proofs/groups.rs"]
mod group_proofs;
