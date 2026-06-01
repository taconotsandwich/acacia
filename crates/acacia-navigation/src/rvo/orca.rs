//! ORCA (Optimal Reciprocal Collision Avoidance) half-plane construction.
//!
//! For each neighbor pair the velocity obstacle `VO_{A|B}^tau` is the set of
//! relative velocities that lead to collision within `tau` seconds. The ORCA
//! half-plane is the set of velocities for agent A such that, if both A and
//! B move by the reciprocal share of the avoidance displacement `u`, they
//! will not collide within `tau`.
//!
//! References:
//! - van den Berg, Guy, Lin, Manocha (2011). "Reciprocal n-body Collision
//!   Avoidance". International Symposium on Robotics Research.
//! - The reference RVO2 C++ library, whose half-plane geometry this module
//!   mirrors (cone vs. cap selection, sign of `u`, parametrization of
//!   obstacle segments).

#![allow(dead_code)] // exported for the simulation driver in `mod.rs` and tests

use glam::Vec2;

/// A 2D half-plane constraint of the form `n . (v - point) >= 0` where
/// `normal = n` is a unit vector and `point` lies on the boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrcaPlane {
    /// Point on the half-plane boundary.
    pub point: Vec2,
    /// Outward (inward-feasible) unit normal of the half-plane.
    pub normal: Vec2,
}

const EPSILON: f32 = 1.0e-5;

/// Construct the ORCA half-plane for agent A induced by neighbor B.
///
/// `share` is the fraction of the avoidance displacement `u` borne by A. The
/// classical ORCA formulation uses `0.5` (reciprocal sharing); priority-
/// weighted ORCA uses `priority_B / (priority_A + priority_B)`. Higher
/// priority (lower numeric value) means A bears less of the displacement.
pub(crate) fn compute_agent_orca_plane(
    self_position: Vec2,
    self_velocity: Vec2,
    self_radius: f32,
    other_position: Vec2,
    other_velocity: Vec2,
    other_radius: f32,
    time_horizon: f32,
    share: f32,
) -> OrcaPlane {
    // Relative geometry from A's frame.
    let relative_position = other_position - self_position;
    let relative_velocity = self_velocity - other_velocity;
    let dist_sq = relative_position.length_squared();
    let combined_radius = self_radius + other_radius;
    let combined_radius_sq = combined_radius * combined_radius;
    let inv_tau = 1.0 / time_horizon.max(EPSILON);

    let u: Vec2;
    let normal: Vec2;

    if dist_sq > combined_radius_sq {
        // No collision yet. Build the truncated VO (a cone with apex at
        // origin and base centered at `relative_position / tau` with radius
        // `combined_radius / tau`).
        let w = relative_velocity - relative_position * inv_tau;
        let w_length_sq = w.length_squared();
        let dot_w_rp = w.dot(relative_position);

        // The line through the origin and `relative_position` separates the
        // truncation cap (front) from the legs of the cone. When the
        // projection of `w` onto `relative_position` is negative and its
        // squared length is bounded by `(combined_radius / tau)^2 * dist_sq`,
        // the closest point on the VO boundary to `relative_velocity` lies
        // on the cap.
        if dot_w_rp < 0.0 && dot_w_rp * dot_w_rp > combined_radius_sq * w_length_sq {
            // Project onto the truncation circle.
            let w_length = w_length_sq.sqrt();
            normal = w / w_length.max(EPSILON);
            u = (combined_radius * inv_tau - w_length) * normal;
        } else {
            // Project onto one of the cone legs. Tangent length from A to the
            // cap circle of radius `combined_radius` at distance `sqrt(dist_sq)`:
            let leg = (dist_sq - combined_radius_sq).sqrt();
            // Determine which side of the cone `relative_velocity` lies on.
            // Cross product of `relative_position` and `relative_velocity`
            // identifies left vs. right leg.
            let cross = relative_position.perp_dot(relative_velocity);
            let leg_direction;
            if cross > 0.0 {
                // Left leg.
                leg_direction = Vec2::new(
                    relative_position.x * leg - relative_position.y * combined_radius,
                    relative_position.x * combined_radius + relative_position.y * leg,
                ) / dist_sq;
            } else {
                // Right leg (mirrored).
                leg_direction = Vec2::new(
                    relative_position.x * leg + relative_position.y * combined_radius,
                    -relative_position.x * combined_radius + relative_position.y * leg,
                ) / dist_sq;
            }
            let dot_dir = relative_velocity.dot(leg_direction);
            u = leg_direction * dot_dir - relative_velocity;
            // Outward normal of the leg points perpendicular to the leg into
            // the feasible side, which is the same direction as `u`.
            let u_length = u.length();
            normal = if u_length > EPSILON {
                u / u_length
            } else {
                // Degenerate; pick any perpendicular.
                Vec2::new(-leg_direction.y, leg_direction.x)
            };
        }
    } else {
        // Already overlapping: collapse the VO to a unit-time cap (use a 1/dt
        // approximation; we use `inv_tau` as a fallback because step's `dt`
        // is not threaded here, and any reasonable positive scaling forces
        // separation in the next tick).
        let inv_time_step = inv_tau;
        let w = relative_velocity - relative_position * inv_time_step;
        let w_length = w.length();
        if w_length < EPSILON {
            // Same velocity & same position: arbitrary direction.
            normal = Vec2::new(1.0, 0.0);
            u = normal * (combined_radius * inv_time_step);
        } else {
            normal = w / w_length;
            u = (combined_radius * inv_time_step - w_length) * normal;
        }
    }

    OrcaPlane {
        point: self_velocity + share * u,
        normal,
    }
}

/// Construct the ORCA half-plane for an agent induced by a static line-
/// segment obstacle on the XZ plane.
///
/// The obstacle is treated as immobile, so the agent bears the full
/// displacement (no reciprocal sharing). The segment runs from `segment_start`
/// to `segment_end` (counter-clockwise winding around walkable area is
/// expected by carving but the construction here works for either winding).
pub(crate) fn compute_obstacle_orca_plane(
    self_position: Vec2,
    self_velocity: Vec2,
    self_radius: f32,
    segment_start: Vec2,
    segment_end: Vec2,
    time_horizon: f32,
) -> Option<OrcaPlane> {
    // Translate segment into the agent's local frame.
    let p1 = segment_start - self_position;
    let p2 = segment_end - self_position;

    // Project the agent (origin) onto the segment to find the closest point
    // and the perpendicular distance to the supporting line.
    let segment = p2 - p1;
    let segment_length_sq = segment.length_squared();
    if segment_length_sq < EPSILON {
        return None;
    }
    let t = (-p1).dot(segment) / segment_length_sq;
    let nearest = if t <= 0.0 {
        p1
    } else if t >= 1.0 {
        p2
    } else {
        p1 + segment * t
    };
    let dist_sq = nearest.length_squared();
    if dist_sq < EPSILON {
        // Agent overlaps the segment; emit a plane pushing perpendicular to
        // the segment in the direction of the agent's current velocity (or a
        // canonical perpendicular if zero).
        let mut normal = Vec2::new(-segment.y, segment.x);
        let nl = normal.length();
        if nl < EPSILON {
            return None;
        }
        normal /= nl;
        if normal.dot(self_velocity) < 0.0 {
            normal = -normal;
        }
        return Some(OrcaPlane {
            point: self_velocity,
            normal,
        });
    }
    let dist = dist_sq.sqrt();

    // If the agent is already closer than `radius` to the segment, the
    // half-plane forbids any motion that further reduces the distance.
    if dist < self_radius {
        let normal = -nearest / dist;
        // Boundary line offset such that the plane forbids approaching by
        // more than `radius - dist`. The plane passes through the agent's
        // current velocity, requiring the agent to move strictly away.
        return Some(OrcaPlane {
            point: self_velocity,
            normal,
        });
    }

    // Standard case: build the obstacle's VO and pick the closest boundary.
    // The VO is bounded by two rays tangent to the inflated obstacle from the
    // origin, plus an arc connecting them. We approximate by treating the
    // closest point as if it were a stationary disc of radius `self_radius`.
    let inv_tau = 1.0 / time_horizon.max(EPSILON);
    // VO apex / cap construction parallels the agent case, using the
    // perpendicular displacement to the segment.
    let w = self_velocity - nearest * inv_tau;
    let w_length_sq = w.length_squared();
    let dot_w_n = w.dot(nearest);

    let u;
    let normal;
    if dot_w_n < 0.0 && dot_w_n * dot_w_n > self_radius * self_radius * w_length_sq {
        // Project onto the truncation cap.
        let w_length = w_length_sq.sqrt();
        normal = w / w_length.max(EPSILON);
        u = (self_radius * inv_tau - w_length) * normal;
    } else {
        // Project onto a tangent leg. Mirror the agent-vs-agent leg geometry.
        let leg = (dist_sq - self_radius * self_radius).sqrt();
        let cross = nearest.perp_dot(self_velocity);
        let r = self_radius;
        let leg_direction = if cross > 0.0 {
            Vec2::new(
                nearest.x * leg - nearest.y * r,
                nearest.x * r + nearest.y * leg,
            ) / dist_sq
        } else {
            Vec2::new(
                nearest.x * leg + nearest.y * r,
                -nearest.x * r + nearest.y * leg,
            ) / dist_sq
        };
        let dot_dir = self_velocity.dot(leg_direction);
        u = leg_direction * dot_dir - self_velocity;
        let u_length = u.length();
        normal = if u_length > EPSILON {
            u / u_length
        } else {
            Vec2::new(-leg_direction.y, leg_direction.x)
        };
    }

    Some(OrcaPlane {
        point: self_velocity + u,
        normal,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() < tol
    }

    #[test]
    fn orca_half_plane_for_head_on_collision_pushes_apart() {
        // Two agents at (-2, 0) and (2, 0) moving toward each other at speed
        // 2 along +/-x. With tau = 1.5 and combined radius = 1.0, the
        // collision lies within the time horizon and the relative velocity
        // (4, 0) projects onto a leg of the velocity-obstacle cone (not the
        // cap, because the velocity exceeds the cap-center rate). The
        // resulting half-plane forbids the agent's current velocity (2, 0)
        // -- the LP will drive it sideways to swerve around the obstacle.
        let plane = compute_agent_orca_plane(
            Vec2::new(-2.0, 0.0), // self position
            Vec2::new(2.0, 0.0),  // self velocity (+x)
            0.5,                  // self radius
            Vec2::new(2.0, 0.0),  // other position
            Vec2::new(-2.0, 0.0), // other velocity (-x)
            0.5,                  // other radius
            1.5,                  // time horizon
            0.5,                  // share
        );
        // Normal must be a unit vector.
        assert!(
            (plane.normal.length() - 1.0).abs() < 1e-3,
            "normal should be unit length, got {}",
            plane.normal.length()
        );
        // The normal must push the agent OFF its current velocity (the
        // preferred (+x) motion is on the wrong side of the half-plane).
        // n . (v_pref - point) >= 0 should be FALSE for the head-on case.
        let v_pref = Vec2::new(2.0, 0.0);
        let side = plane.normal.dot(v_pref - plane.point);
        assert!(
            side < -1e-3,
            "preferred velocity should be infeasible (forced to swerve), got side {side}"
        );
        // Specifically, the normal must oppose +x motion (negative x
        // component) so that constraining `v.x` reduces approach.
        assert!(
            plane.normal.x < -0.1,
            "expected normal with negative x component, got {:?}",
            plane.normal
        );
    }

    #[test]
    fn obstacle_half_plane_from_segment_constrains_velocity_along_normal() {
        // Wall at x=2 between (2, -5) and (2, 5). Agent at origin moving
        // +x fast enough to collide within tau=0.5. The agent's preferred
        // velocity sits inside the obstacle VO, so the resulting half-plane
        // must forbid the current velocity (forcing the LP to swerve).
        let self_velocity = Vec2::new(5.0, 0.0);
        let plane = compute_obstacle_orca_plane(
            Vec2::new(0.0, 0.0),
            self_velocity,
            0.5,
            Vec2::new(2.0, -5.0),
            Vec2::new(2.0, 5.0),
            0.5,
        )
        .expect("obstacle plane present");
        // Normal is a unit vector.
        assert!(approx_eq(plane.normal.length(), 1.0, 1e-3));
        // The half-plane normal has a non-trivial negative-x component, so
        // moving further along +x is restricted by this constraint.
        assert!(
            plane.normal.x < -0.1,
            "expected normal with negative x component, got {:?}",
            plane.normal
        );
        // The current velocity is on the infeasible side: `n . (v - p) < 0`.
        let side = plane.normal.dot(self_velocity - plane.point);
        assert!(
            side < -1e-3,
            "current velocity should be infeasible, got side {side}"
        );
    }
}
