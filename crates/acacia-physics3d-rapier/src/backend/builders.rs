/// Override total mass while retaining the inertia of the attached geometry.
/// The overridden mass is distributed uniformly over that geometry.
fn apply_mass_override(
    mass_override: Option<f32>,
    body_handle: RigidBodyHandle,
    backend: &mut RapierBackend3D,
) {
    let Some(desired_mass) = mass_override else {
        return;
    };

    // Collect collider handles first to avoid overlapping borrows.
    let collider_handles: SmallVec<[ColliderHandle; 4]> = backend
        .rigid_body_set
        .get(body_handle)
        .map(|b| b.colliders().iter().copied().collect())
        .unwrap_or_default();

    let desired_mass = desired_mass.max(0.0);
    let mut mass_properties = collider_handles
        .iter()
        .filter_map(|handle| {
            let collider = backend.collider_set.get(*handle)?;
            let pose = collider.position_wrt_parent()?;
            Some(collider.shape().mass_properties(1.0).transform_by(pose))
        })
        .reduce(|a, b| a + b);
    if let Some(properties) = &mut mass_properties {
        properties.set_mass(desired_mass, true);
    }

    // Zero all collider densities so auto-computed mass becomes ~0.
    for ch in &collider_handles {
        if let Some(col) = backend.collider_set.get_mut(*ch) {
            col.set_density(0.0);
        }
    }

    // A scalar additional mass alone has no inertia after zeroing the
    // colliders. Keep their geometric inertia and update queries immediately.
    if let Some(body) = backend.rigid_body_set.get_mut(body_handle) {
        if let Some(properties) = mass_properties {
            body.set_additional_mass_properties(properties, false);
        } else {
            body.set_additional_mass(desired_mass, false);
        }
        body.recompute_mass_properties_from_colliders(&backend.collider_set);
    }
}

pub fn body_type_to_rapier(bt: acacia_core::BodyType) -> RigidBodyType {
    match bt {
        acacia_core::BodyType::Dynamic => RigidBodyType::Dynamic,
        acacia_core::BodyType::Kinematic => RigidBodyType::KinematicPositionBased,
        acacia_core::BodyType::Static => RigidBodyType::Fixed,
    }
}

/// Whether `body` already holds the pose and every setting `sync_entity`
/// applies from `rb`.
fn body_matches(body: &RigidBody, rb: &Rigidbody3D, pose: &Pose) -> bool {
    let locked = body.locked_axes();
    body.position() == pose
        && body.next_position() == pose
        && body.body_type() == body_type_to_rapier(rb.body_type)
        && body.gravity_scale() == rb.gravity_scale
        && body.linear_damping() == rb.linear_damping
        && body.angular_damping() == rb.angular_damping
        && locked.contains(LockedAxes::TRANSLATION_LOCKED_X) == rb.freeze_position.x
        && locked.contains(LockedAxes::TRANSLATION_LOCKED_Y) == rb.freeze_position.y
        && locked.contains(LockedAxes::TRANSLATION_LOCKED_Z) == rb.freeze_position.z
        && locked.contains(LockedAxes::ROTATION_LOCKED_X) == rb.freeze_rotation.x
        && locked.contains(LockedAxes::ROTATION_LOCKED_Y) == rb.freeze_rotation.y
        && locked.contains(LockedAxes::ROTATION_LOCKED_Z) == rb.freeze_rotation.z
        && body.is_ccd_enabled() == rb.ccd_enabled
}

pub fn build_rapier_body(
    rb: &Rigidbody3D,
    transform: &GlobalTransform3D,
    config: &PhysicsConfig3D,
) -> RigidBody {
    let builder = match rb.body_type {
        acacia_core::BodyType::Dynamic => RigidBodyBuilder::dynamic(),
        acacia_core::BodyType::Kinematic => RigidBodyBuilder::kinematic_position_based(),
        acacia_core::BodyType::Static => RigidBodyBuilder::fixed(),
    };

    let iso = isometry_to_rapier(transform.position, transform.rotation);

    let mut body = builder
        .pose(iso)
        .gravity_scale(rb.gravity_scale)
        .linear_damping(rb.linear_damping)
        .angular_damping(rb.angular_damping)
        .enabled_translations(
            !rb.freeze_position.x,
            !rb.freeze_position.y,
            !rb.freeze_position.z,
        )
        .enabled_rotations(
            !rb.freeze_rotation.x,
            !rb.freeze_rotation.y,
            !rb.freeze_rotation.z,
        )
        .ccd_enabled(rb.ccd_enabled)
        .build();

    body.activation_mut().normalized_linear_threshold = config.linear_sleep_threshold;
    body.activation_mut().angular_threshold = config.angular_sleep_threshold;

    body
}

pub fn build_rapier_collider(collider: &EcsCollider, props: Option<&ColliderProps3D>) -> Collider {
    build_rapier_collider_inner(collider, props, false)
}

fn build_rapier_collider_inner(
    collider: &EcsCollider,
    props: Option<&ColliderProps3D>,
    force_convex_decomposition: bool,
) -> Collider {
    let builder = match collider {
        EcsCollider::Sphere { radius } => ColliderBuilder::ball(*radius),
        EcsCollider::Box { half_extents } => {
            ColliderBuilder::cuboid(half_extents.x, half_extents.y, half_extents.z)
        }
        EcsCollider::Capsule {
            half_height,
            radius,
        } => ColliderBuilder::capsule_y(*half_height, *radius),
        EcsCollider::Cylinder {
            half_height,
            radius,
        } => ColliderBuilder::cylinder(*half_height, *radius),
        EcsCollider::Cone {
            half_height,
            radius,
        } => ColliderBuilder::cone(*half_height, *radius),
        EcsCollider::ConvexHull { points } => {
            let rapier_points: Vec<Vector> =
                points.iter().map(|p| Vector::new(p.x, p.y, p.z)).collect();
            ColliderBuilder::convex_hull(&rapier_points)
                .unwrap_or_else(|| ColliderBuilder::ball(0.5))
        }
        EcsCollider::TriMesh { vertices, indices } => {
            let rapier_verts: Vec<Vector> = vertices
                .iter()
                .map(|v| Vector::new(v.x, v.y, v.z))
                .collect();
            if force_convex_decomposition {
                ColliderBuilder::convex_decomposition(&rapier_verts, indices)
            } else {
                ColliderBuilder::trimesh(rapier_verts, indices.clone())
                    .unwrap_or_else(|_| ColliderBuilder::ball(0.5))
            }
        }
        EcsCollider::Heightfield { heights, scale } => {
            let nrows = heights.len();
            let ncols = if nrows > 0 { heights[0].len() } else { 0 };
            let flat: Vec<f32> = heights.iter().flat_map(|row| row.iter().copied()).collect();
            let array = Array2::new(nrows, ncols, flat);
            ColliderBuilder::heightfield(array, Vector::new(scale.x, scale.y, scale.z))
        }
    };

    let builder = if let Some(props) = props {
        let offset = vec3_to_rapier(props.offset);
        builder
            .sensor(props.is_trigger)
            .density(props.density)
            .friction(props.material.friction)
            .restitution(props.material.restitution)
            .contact_skin(props.contact_skin)
            .translation(offset)
    } else {
        builder
    };

    let builder = builder.collision_groups(collider_interaction_groups(props));

    builder.build()
}

pub fn build_rapier_joint(joint: &Joint3D) -> GenericJoint {
    let anchor_a = vec3_to_rapier(joint.anchor_a);
    let anchor_b = vec3_to_rapier(joint.anchor_b);

    match &joint.joint_type {
        JointType3D::Fixed => GenericJointBuilder::new(JointAxesMask::LOCKED_FIXED_AXES)
            .local_anchor1(anchor_a)
            .local_anchor2(anchor_b)
            .build(),
        JointType3D::Revolute {
            axis,
            limits,
            motor,
        } => {
            let axis_v = vec3_to_rapier(*axis);
            let mut j = RevoluteJoint::new(axis_v);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            if let Some((min, max)) = limits {
                j.set_limits([*min, *max]);
            }
            if let Some(m) = motor {
                j.set_motor(m.target_position, m.target_velocity, m.stiffness, m.damping);
                j.set_motor_max_force(m.max_force);
            }
            j.data
        }
        JointType3D::Prismatic {
            axis,
            limits,
            motor,
        } => {
            let axis_v = vec3_to_rapier(*axis);
            let mut j = PrismaticJoint::new(axis_v);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            if let Some((min, max)) = limits {
                j.set_limits([*min, *max]);
            }
            if let Some(m) = motor {
                j.set_motor(m.target_position, m.target_velocity, m.stiffness, m.damping);
                j.set_motor_max_force(m.max_force);
            }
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
            let rapier_locked = rapier_axes_from_mask(*locked_axes);
            let mut j = GenericJointBuilder::new(rapier_locked)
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
                    j.set_motor(
                        *axis,
                        m.target_position,
                        m.target_velocity,
                        m.stiffness,
                        m.damping,
                    );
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
            j.data
                .set_limits(JointAxis::LinX, [*min_distance, *max_distance]);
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

fn rapier_axes_from_mask(mask: JointAxesMask3D) -> JointAxesMask {
    use rapier3d::prelude::JointAxesMask as R;
    use JointAxesMask3D as E;

    let mut result = R::empty();
    if mask.contains(E::LIN_X) {
        result |= R::LIN_X;
    }
    if mask.contains(E::LIN_Y) {
        result |= R::LIN_Y;
    }
    if mask.contains(E::LIN_Z) {
        result |= R::LIN_Z;
    }
    if mask.contains(E::ANG_X) {
        result |= R::ANG_X;
    }
    if mask.contains(E::ANG_Y) {
        result |= R::ANG_Y;
    }
    if mask.contains(E::ANG_Z) {
        result |= R::ANG_Z;
    }
    result
}

fn collider_interaction_groups(props: Option<&ColliderProps3D>) -> InteractionGroups {
    let filter = props.map(|props| props.filter).unwrap_or_default();
    InteractionGroups::new(
        Group::from_bits_retain(filter.membership),
        Group::from_bits_retain(filter.mask),
        InteractionTestMode::And,
    )
}

#[cfg(kani)]
#[path = "../proofs/groups.rs"]
mod group_proofs;
