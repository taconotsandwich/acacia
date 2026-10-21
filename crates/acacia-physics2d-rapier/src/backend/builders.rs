// -------------------------------------------------------------------------
// Helpers (private to the crate)
// -------------------------------------------------------------------------

/// Map a `CombineMode2D` to the rapier-native `CoefficientCombineRule`. Free
/// function rather than a `From` impl because the orphan rule forbids
/// implementing a foreign trait for a foreign type from this crate.
pub(crate) fn combine_rule_2d(mode: CombineMode2D) -> CoefficientCombineRule {
    match mode {
        CombineMode2D::Average => CoefficientCombineRule::Average,
        CombineMode2D::Minimum => CoefficientCombineRule::Min,
        CombineMode2D::Maximum => CoefficientCombineRule::Max,
        CombineMode2D::Multiply => CoefficientCombineRule::Multiply,
    }
}

fn body_type_to_rapier(bt: BodyType2D) -> RigidBodyType {
    match bt {
        BodyType2D::Dynamic => RigidBodyType::Dynamic,
        BodyType2D::Kinematic => RigidBodyType::KinematicPositionBased,
        BodyType2D::Static => RigidBodyType::Fixed,
    }
}

fn build_rapier_body(rb: &Rigidbody2D, pose: rapier2d::math::Pose) -> RigidBody {
    let mut builder = match rb.body_type {
        BodyType2D::Dynamic => RigidBodyBuilder::dynamic(),
        BodyType2D::Kinematic => RigidBodyBuilder::kinematic_position_based(),
        BodyType2D::Static => RigidBodyBuilder::fixed(),
    };

    builder = builder
        .pose(pose)
        .gravity_scale(rb.gravity_scale)
        .linear_damping(rb.linear_damping)
        .angular_damping(rb.angular_damping)
        .enabled_translations(!rb.freeze_position.x, !rb.freeze_position.y)
        .ccd_enabled(rb.ccd_enabled);

    if rb.freeze_rotation {
        builder = builder.lock_rotations();
    }

    builder.build()
}

fn build_rapier_collider(
    collider: &Collider2D,
    props: Option<&ColliderProps2D>,
) -> Option<Collider> {
    // For Capsule, the local axis is Y (`capsule_y`), matching the
    // `Collider2D::Capsule` doc-comment and the 3D analogue's vertical-axis
    // convention. Polygon expects a convex CCW vertex list — non-convex
    // input causes `convex_polyline` to return `None`, in which case we
    // warn and skip insertion (the rigid body still lives, just without a
    // collider on this entity). Edge lowers to an open polyline, one segment
    // per consecutive point pair; fewer than two finite points is skipped the
    // same way.
    let mut builder = match collider {
        Collider2D::Circle { radius } => ColliderBuilder::ball(*radius),
        Collider2D::Box { half_extents } => ColliderBuilder::cuboid(half_extents.x, half_extents.y),
        Collider2D::Capsule {
            half_height,
            radius,
        } => ColliderBuilder::capsule_y(*half_height, *radius),
        Collider2D::Polygon { vertices } => {
            let points: Vec<_> = vertices.iter().map(|v| vec2_to_rapier(*v)).collect();
            match ColliderBuilder::convex_polyline(points) {
                Some(b) => b,
                None => {
                    tracing::warn!(
                        "Collider2D::Polygon rejected by rapier (non-convex or fewer than 3 vertices), skipping collider"
                    );
                    return None;
                }
            }
        }
        Collider2D::Edge { points } => {
            if !Collider2D::is_valid_edge(points) {
                tracing::warn!(
                    "Collider2D::Edge needs at least two finite points, skipping collider"
                );
                return None;
            }
            let points = points.iter().map(|v| vec2_to_rapier(*v)).collect();
            ColliderBuilder::polyline(points, None)
        }
    };

    if let Some(props) = props {
        builder = builder
            .sensor(props.is_trigger)
            .density(props.density)
            .contact_skin(props.contact_skin)
            .translation(vec2_to_rapier(props.offset))
            .friction(props.material.friction)
            .restitution(props.material.restitution)
            // Honor PhysicsMaterial2D combine modes via rapier-native semantics.
            // (3D still uses rapier default Average; will converge later.)
            .friction_combine_rule(combine_rule_2d(props.material.friction_combine))
            .restitution_combine_rule(combine_rule_2d(props.material.restitution_combine));
    }

    builder = builder.collision_groups(compute_interaction_groups(props));
    Some(builder.build())
}

fn compute_interaction_groups(props: Option<&ColliderProps2D>) -> InteractionGroups {
    let filter = props.map(|props| props.filter).unwrap_or_default();
    InteractionGroups::new(
        Group::from_bits_retain(filter.membership),
        Group::from_bits_retain(filter.mask),
        InteractionTestMode::And,
    )
}

/// Zero collider densities, recompute mass props, then set additional mass to
/// the user-specified override.
fn apply_mass_override(
    mass_override: Option<f32>,
    body_handle: RigidBodyHandle,
    pw: &mut RapierBackend2D,
) {
    let Some(desired) = mass_override else {
        return;
    };
    let collider_handles: Vec<ColliderHandle> = pw
        .rigid_body_set
        .get(body_handle)
        .map(|b| b.colliders().to_vec())
        .unwrap_or_default();
    for ch in &collider_handles {
        if let Some(col) = pw.collider_set.get_mut(*ch) {
            col.set_density(0.0);
        }
    }
    if let Some(body) = pw.rigid_body_set.get_mut(body_handle) {
        body.recompute_mass_properties_from_colliders(&pw.collider_set);
        body.set_additional_mass(desired.max(0.0), false);
    }
}

/// Translate a `Joint2D` into a rapier `GenericJoint`. Maps:
/// - `Fixed` → `FixedJoint`
/// - `Revolute` → `RevoluteJoint` (Z-axis hinge, no axis parameter in 2D)
/// - `Prismatic` → `PrismaticJoint` with the configured local axis
/// - `Distance` → `RopeJoint` (max-distance constraint)
/// - `Spring` → `SpringJoint`
pub(crate) fn build_rapier_joint_2d(joint: &Joint2D) -> GenericJoint {
    let anchor_a = vec2_to_rapier(joint.anchor_a);
    let anchor_b = vec2_to_rapier(joint.anchor_b);

    match &joint.joint_type {
        JointType2D::Fixed => {
            let mut j = FixedJoint::new();
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data
        }
        JointType2D::Revolute { limits, motor } => {
            let mut j = RevoluteJoint::new();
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
        JointType2D::Prismatic {
            axis,
            limits,
            motor,
        } => {
            let mut j = PrismaticJoint::new(vec2_to_rapier(*axis));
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
        JointType2D::Distance { max_distance } => {
            let mut j = RopeJoint::new(*max_distance);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data
        }
        JointType2D::Spring {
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

#[cfg(kani)]
#[path = "../proofs/groups.rs"]
mod group_proofs;
