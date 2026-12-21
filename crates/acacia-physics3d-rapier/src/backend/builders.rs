use acacia_core::BodyType;
use acacia_ecs::WorldTransform3D;
use acacia_physics_rapier::common::configure_joint_limits_and_motor;
use acacia_physics_rapier::dim3::{body_type_to_rapier, interaction_groups, isometry_to_rapier, vec3_to_rapier};
use acacia_physics3d::{
    Collider3D as EcsCollider, ColliderProps3D, Joint3D, JointAxesMask as EcsJointAxesMask, JointType3D,
    PhysicsSettings3D, Rigidbody3D,
};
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
        BodyType::Static => RigidBodyBuilder::fixed(),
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

pub fn build_rapier_collider(collider: &EcsCollider, props: Option<&ColliderProps3D>) -> Collider {
    build_rapier_collider_inner(collider, props, false)
}

pub(super) fn build_rapier_collider_inner(
    collider: &EcsCollider,
    props: Option<&ColliderProps3D>,
    force_convex_decomposition: bool,
) -> Collider {
    let builder = match collider {
        EcsCollider::Sphere { radius } => ColliderBuilder::ball(*radius),
        EcsCollider::Box { half_extents } => ColliderBuilder::cuboid(half_extents.x, half_extents.y, half_extents.z),
        EcsCollider::Capsule { half_height, radius } => ColliderBuilder::capsule_y(*half_height, *radius),
        EcsCollider::Cylinder { half_height, radius } => ColliderBuilder::cylinder(*half_height, *radius),
        EcsCollider::Cone { half_height, radius } => ColliderBuilder::cone(*half_height, *radius),
        EcsCollider::ConvexHull { points } => {
            let rapier_points: Vec<Vector> = points.iter().map(|p| vec3_to_rapier(*p)).collect();
            ColliderBuilder::convex_hull(&rapier_points).unwrap_or_else(|| ColliderBuilder::ball(0.5))
        }
        EcsCollider::Mesh { vertices, indices } => {
            let rapier_verts: Vec<Vector> = vertices.iter().map(|v| vec3_to_rapier(*v)).collect();
            if force_convex_decomposition {
                ColliderBuilder::convex_decomposition(&rapier_verts, indices)
            } else {
                ColliderBuilder::trimesh(rapier_verts, indices.clone()).unwrap_or_else(|_| ColliderBuilder::ball(0.5))
            }
        }
        EcsCollider::Heightfield { heights, scale } => {
            let nrows = heights.len();
            let ncols = if nrows > 0 { heights[0].len() } else { 0 };
            let flat: Vec<f32> = heights.iter().flat_map(|row| row.iter().copied()).collect();
            ColliderBuilder::heightfield(Array2::new(nrows, ncols, flat), vec3_to_rapier(*scale))
        }
    };

    let builder = if let Some(props) = props {
        builder
            .sensor(props.is_trigger)
            .density(props.density)
            .friction(props.material.friction)
            .restitution(props.material.restitution)
            .contact_skin(props.contact_skin)
            .translation(vec3_to_rapier(props.offset))
    } else {
        builder
    };

    builder.collision_groups(collider_interaction_groups(props)).build()
}

pub fn build_rapier_joint(joint: &Joint3D) -> GenericJoint {
    let anchor_a = vec3_to_rapier(joint.anchor_a);
    let anchor_b = vec3_to_rapier(joint.anchor_b);

    match &joint.joint_type {
        JointType3D::Fixed => GenericJointBuilder::new(JointAxesMask::LOCKED_FIXED_AXES)
            .local_anchor1(anchor_a)
            .local_anchor2(anchor_b)
            .build(),
        JointType3D::Revolute { axis, limits, motor } => {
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
        JointType3D::Prismatic { axis, limits, motor } => {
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
        JointType3D::Spherical {
            swing_limit,
            twist_limits,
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
        JointType3D::Generic {
            locked_axes,
            linear_limits,
            angular_limits,
            motors,
        } => {
            let mut j = GenericJointBuilder::new(rapier_axes_from_mask(*locked_axes))
                .local_anchor1(anchor_a)
                .local_anchor2(anchor_b)
                .build();

            let lin_axes = [JointAxis::LinX, JointAxis::LinY, JointAxis::LinZ];
            let ang_axes = [JointAxis::AngX, JointAxis::AngY, JointAxis::AngZ];
            for (i, axis) in lin_axes.iter().enumerate() {
                if let Some((min, max)) = linear_limits[i] {
                    j.set_limits(*axis, [min, max]);
                }
            }
            for (i, axis) in ang_axes.iter().enumerate() {
                if let Some((min, max)) = angular_limits[i] {
                    j.set_limits(*axis, [min, max]);
                }
            }

            let all_axes = [
                JointAxis::LinX,
                JointAxis::LinY,
                JointAxis::LinZ,
                JointAxis::AngX,
                JointAxis::AngY,
                JointAxis::AngZ,
            ];
            for (i, axis) in all_axes.iter().enumerate() {
                if let Some(m) = &motors[i] {
                    j.set_motor(*axis, m.target_position, m.target_velocity, m.stiffness, m.damping);
                    j.set_motor_max_force(*axis, m.max_force);
                }
            }
            j
        }
        JointType3D::Rope {
            min_distance,
            max_distance,
        } => {
            let mut j = RopeJoint::new(*max_distance);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data.set_limits(JointAxis::LinX, [*min_distance, *max_distance]);
            j.data
        }
        JointType3D::Spring {
            rest_length,
            stiffness,
            damping,
        } => {
            let mut j = SpringJoint::new(*rest_length, *stiffness, *damping);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data
        }
    }
}

fn rapier_axes_from_mask(mask: EcsJointAxesMask) -> JointAxesMask {
    use EcsJointAxesMask as E;
    use rapier3d::prelude::JointAxesMask as R;

    let mut result = R::empty();
    for (flag, rapier_flag) in [
        (E::LIN_X, R::LIN_X),
        (E::LIN_Y, R::LIN_Y),
        (E::LIN_Z, R::LIN_Z),
        (E::ANG_X, R::ANG_X),
        (E::ANG_Y, R::ANG_Y),
        (E::ANG_Z, R::ANG_Z),
    ] {
        if mask.contains(flag) {
            result |= rapier_flag;
        }
    }
    result
}

pub(super) fn collider_interaction_groups(props: Option<&ColliderProps3D>) -> InteractionGroups {
    interaction_groups(props)
}

#[cfg(kani)]
#[path = "../proofs/groups.rs"]
mod group_proofs;
