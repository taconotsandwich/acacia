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
    // convention. Polygon accepts simple outlines in either winding.
    // Edge is an open polyline with one segment per consecutive point pair.
    // Invalid outlines are warned about and skipped.
    let mut builder = match collider {
        Collider2D::Circle { radius } => ColliderBuilder::ball(*radius),
        Collider2D::Box { half_extents } => ColliderBuilder::cuboid(half_extents.x, half_extents.y),
        Collider2D::Capsule {
            half_height,
            radius,
        } => ColliderBuilder::capsule_y(*half_height, *radius),
        Collider2D::Polygon { vertices } => polygon_collider_builder(vertices)?,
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

/// Lower a `Collider2D::Polygon` outline, given in either winding. A convex
/// outline stays one convex shape (reordered counter-clockwise first, which
/// `convex_polyline` assumes but does not check); a concave one is split into
/// convex parts by `convex_decomposition` over the closed outline. Returns
/// `None` after a warning for fewer than three vertices, a non-finite
/// coordinate, a self-intersecting outline, or one with no area.
fn polygon_collider_builder(vertices: &[Vec2]) -> Option<ColliderBuilder> {
    if vertices.len() < 3 || !vertices.iter().all(|v| v.is_finite()) {
        tracing::warn!(
            "Collider2D::Polygon needs at least three finite vertices, skipping collider"
        );
        return None;
    }
    if polygon_self_intersects(vertices) {
        tracing::warn!("Collider2D::Polygon outline intersects itself, skipping collider");
        return None;
    }
    let area = polygon_signed_area_x2(vertices);
    if area == 0.0 {
        tracing::warn!("Collider2D::Polygon outline has no area, skipping collider");
        return None;
    }
    let mut points: Vec<_> = vertices.iter().map(|v| vec2_to_rapier(*v)).collect();
    if area < 0.0 {
        points.reverse();
    }
    if polygon_is_convex(vertices, area) {
        let built = ColliderBuilder::convex_polyline(points);
        if built.is_none() {
            tracing::warn!(
                "Collider2D::Polygon rejected by rapier (degenerate outline), skipping collider"
            );
        }
        return built;
    }
    let count = vertices.len() as u32;
    let indices: Vec<[u32; 2]> = (0..count).map(|i| [i, (i + 1) % count]).collect();
    // Preserve concave bays instead of allowing hulls to bridge their floors.
    let parameters = rapier2d::parry::transformation::vhacd::VHACDParameters {
        concavity: 0.0,
        ..Default::default()
    };
    Some(ColliderBuilder::convex_decomposition_with_params(
        &points,
        &indices,
        &parameters,
    ))
}

/// Twice the signed area of the closed outline: positive when the vertices
/// run counter-clockwise, negative when clockwise.
fn polygon_signed_area_x2(vertices: &[Vec2]) -> f64 {
    let n = vertices.len();
    (0..n)
        .map(|i| vertices[i].as_dvec2().perp_dot(vertices[(i + 1) % n].as_dvec2()))
        .sum()
}

/// Whether a simple outline is convex: every turn bends the same way as the
/// winding whose doubled signed area is `area` (straight runs allowed).
fn polygon_is_convex(vertices: &[Vec2], area: f64) -> bool {
    let n = vertices.len();
    (0..n).all(|i| {
        let a = vertices[i].as_dvec2();
        let b = vertices[(i + 1) % n].as_dvec2();
        let c = vertices[(i + 2) % n].as_dvec2();
        (b - a).perp_dot(c - b) * area >= 0.0
    })
}

/// Whether any two non-adjacent edges of the closed outline cross or touch.
fn polygon_self_intersects(vertices: &[Vec2]) -> bool {
    let n = vertices.len();
    (0..n).any(|i| {
        ((i + 2)..n).any(|j| {
            // Edge 0 and edge n - 1 share vertex 0.
            if i == 0 && j == n - 1 {
                return false;
            }
            segments_intersect(
                vertices[i],
                vertices[(i + 1) % n],
                vertices[j],
                vertices[(j + 1) % n],
            )
        })
    })
}

/// Segment-segment intersection, counting a crossing, an endpoint touching
/// the other segment, and collinear overlap.
fn segments_intersect(p1: Vec2, p2: Vec2, q1: Vec2, q2: Vec2) -> bool {
    let pd1 = p1.as_dvec2();
    let pd2 = p2.as_dvec2();
    let qd1 = q1.as_dvec2();
    let qd2 = q2.as_dvec2();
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

/// Whether `p`, already known to be collinear with `a`-`b`, lies on that
/// segment.
fn on_segment(a: Vec2, b: Vec2, p: Vec2) -> bool {
    p.cmpge(a.min(b)).all() && p.cmple(a.max(b)).all()
}
