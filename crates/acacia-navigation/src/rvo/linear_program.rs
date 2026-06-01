//! 2D/3D linear program solver for ORCA velocity selection.
//!
//! The 2D LP finds the velocity closest to `preferred` that satisfies a list
//! of half-plane constraints and lies within a disk of radius `max_speed`.
//! The implementation follows van den Berg et al. (2011): half-planes are
//! processed one by one; whenever a half-plane is violated, the candidate
//! velocity is projected onto its boundary line, and an inner 1D LP optimizes
//! along that line against all previously-seen half-planes and the speed
//! circle.
//!
//! If the 2D LP is infeasible (constraints cannot be simultaneously
//! satisfied), the 3D LP fallback selects the "safest" velocity by lifting
//! each constraint into a (vx, vz, d) space where `d` is a shared maximum-
//! violation slack. Minimizing `d` produces a velocity that minimizes the
//! worst-case violation across the originally infeasible constraints.
//!
//! These functions are pure and deterministic, exposed `pub(crate)` so the
//! `RvoSimulation::step` driver can call them directly.

use glam::Vec2;

use super::orca::OrcaPlane;

/// Treat very small numbers as exactly zero. Bounds chosen empirically to
/// match the original RVO2 implementation while keeping unit tests
/// numerically stable.
const EPSILON: f32 = 1.0e-5;

/// Solve a 2D LP: minimize `|v - preferred|^2` subject to
/// `dot(plane.normal, v - plane.point) >= 0` for every plane, and `|v| <= max_speed`.
///
/// Returns `Ok(velocity)` if all constraints are simultaneously satisfiable,
/// or `Err(infeasible_index)` indicating the first half-plane that could not
/// be honored.
pub(crate) fn solve_lp_2d(
    planes: &[OrcaPlane],
    preferred: Vec2,
    max_speed: f32,
) -> Result<Vec2, usize> {
    let mut result = clamp_to_speed(preferred, max_speed);

    for (i, plane) in planes.iter().enumerate() {
        if plane.normal.dot(result - plane.point) >= 0.0 {
            // Already satisfied (>=0 means inside the feasible half-space).
            continue;
        }
        // Re-optimize along the boundary line of `plane` subject to all
        // previously processed planes and the speed circle.
        match solve_lp_2d_along_line(planes, i, preferred, max_speed) {
            Some(v) => result = v,
            None => return Err(i),
        }
    }
    Ok(result)
}

/// Clamp a velocity to the disk of radius `max_speed`.
fn clamp_to_speed(v: Vec2, max_speed: f32) -> Vec2 {
    let len_sq = v.length_squared();
    if len_sq > max_speed * max_speed && len_sq > 0.0 {
        v * (max_speed / len_sq.sqrt())
    } else {
        v
    }
}

/// Inner 1D LP: optimize along the boundary line of `planes[line_index]`
/// against all previous half-planes and the speed circle. Returns the optimal
/// point on the line (closest to `preferred`) or `None` if no point on the
/// line is feasible.
///
/// The boundary line is parametrized as `plane.point + t * direction`, where
/// `direction = perp(plane.normal)` (90 deg CCW rotation: feasible side is
/// to the left of `direction`).
fn solve_lp_2d_along_line(
    planes: &[OrcaPlane],
    line_index: usize,
    preferred: Vec2,
    max_speed: f32,
) -> Option<Vec2> {
    let plane = &planes[line_index];
    let direction = Vec2::new(-plane.normal.y, plane.normal.x);

    // Intersect the line with the speed circle: solve
    // |plane.point + t * direction|^2 = max_speed^2.
    //   |direction|^2 = 1, so the quadratic in t is:
    //   t^2 + 2 * (plane.point . direction) * t + (|plane.point|^2 - max_speed^2) = 0.
    let dot_pt_dir = plane.point.dot(direction);
    let discriminant =
        dot_pt_dir * dot_pt_dir + max_speed * max_speed - plane.point.length_squared();
    if discriminant < 0.0 {
        // The boundary line lies entirely outside the speed circle.
        return None;
    }
    let sqrt_disc = discriminant.sqrt();
    let mut t_left = -dot_pt_dir - sqrt_disc;
    let mut t_right = -dot_pt_dir + sqrt_disc;

    // Tighten the [t_left, t_right] interval against every prior half-plane.
    //
    // The prior constraint `prior.normal . (v - prior.point) >= 0` becomes,
    // when substituting `v = plane.point + t * direction`:
    //   t * (prior.normal . direction) + prior.normal . (plane.point - prior.point) >= 0
    //   i.e. t * denom >= -numer  where
    //   denom = prior.normal . direction
    //   numer = prior.normal . (plane.point - prior.point)
    // and the constraint becomes:
    //   denom > 0  =>  t >= -numer/denom  (left bound tightens)
    //   denom < 0  =>  t <= -numer/denom  (right bound tightens)
    //   denom == 0 =>  numer >= 0 required (else line is infeasible)
    for prior in &planes[..line_index] {
        let denom = prior.normal.dot(direction);
        let numer = prior.normal.dot(plane.point - prior.point);
        if denom.abs() <= EPSILON {
            // Parallel boundaries: feasible iff the prior plane already
            // contains the current line.
            if numer < 0.0 {
                return None;
            }
            continue;
        }
        let split = -numer / denom;
        if denom > 0.0 {
            t_left = t_left.max(split);
        } else {
            t_right = t_right.min(split);
        }
        if t_left > t_right {
            // Empty interval: line is infeasible.
            return None;
        }
    }

    // Project `preferred` onto the line, then clamp to [t_left, t_right].
    let t_pref = direction.dot(preferred - plane.point);
    let t = t_pref.clamp(t_left, t_right);
    Some(plane.point + t * direction)
}

/// 3D LP fallback used when the 2D LP is infeasible. Selects the "safest"
/// velocity by lifting each remaining half-plane into (vx, vz, d) space and
/// minimizing the maximum-violation slack `d`. The signature mirrors the
/// RVO2 reference but exposes only the Vec2 we care about; internally we
/// track the slack as a scalar maximized across infeasible planes.
///
/// `infeasible_start` is the index returned by [`solve_lp_2d`]: planes at
/// `[0, infeasible_start)` are candidates we must satisfy as before; planes
/// at `[infeasible_start, planes.len())` are the infeasible group whose
/// worst-case violation we minimize.
pub(crate) fn solve_lp_3d_fallback(
    planes: &[OrcaPlane],
    infeasible_start: usize,
    max_speed: f32,
) -> Vec2 {
    // Track the current best slack `d` (largest violation we have committed
    // to) and the velocity that achieves it.
    let mut distance = 0.0_f32;
    let mut result = Vec2::ZERO;

    for i in infeasible_start..planes.len() {
        let plane = &planes[i];
        // The unprocessed plane is violated by at least `distance`; nothing to
        // do unless the current `result` violates it by more.
        if plane.normal.dot(plane.point - result) <= distance {
            continue;
        }
        // Build a projected set of half-planes from all earlier planes
        // (including any infeasible ones up to `i`). Each prior plane is
        // intersected with the current plane to give a new constraint in the
        // lifted space; the 2D LP processes them as ordinary half-planes
        // with the new normal `(prior.normal - plane.normal).normalize()`.
        let mut projected: Vec<OrcaPlane> = Vec::with_capacity(i);
        for j in 0..i {
            let prior = &planes[j];
            let det = plane.normal.perp_dot(prior.normal);
            let new_point;
            if det.abs() <= EPSILON {
                if plane.normal.dot(prior.normal) > 0.0 {
                    // Parallel half-planes on the same side: prior is a
                    // weaker form of plane, skip.
                    continue;
                }
                // Anti-parallel: take the midpoint as the constraint point.
                new_point = (plane.point + prior.point) * 0.5;
            } else {
                // Intersect prior's boundary line with plane's boundary line.
                // Boundary lines: plane.point + s * perp(plane.normal),
                //                 prior.point + t * perp(prior.normal).
                // Take the intersection in `s`-coordinates.
                let plane_dir = Vec2::new(-plane.normal.y, plane.normal.x);
                let s = prior.normal.perp_dot(plane.point - prior.point) / det;
                new_point = plane.point + plane_dir * s;
            }
            let new_normal = (prior.normal - plane.normal).normalize_or_zero();
            if new_normal.length_squared() > 0.0 {
                projected.push(OrcaPlane {
                    point: new_point,
                    normal: new_normal,
                });
            }
        }

        // Optimize against the projected set using `plane.normal` as the
        // "preferred direction" so the inner LP pushes velocity into the
        // current plane's normal as much as possible. The result is the
        // velocity that, among those satisfying the projected constraints
        // and lying inside the speed circle, comes closest to canceling
        // `plane.normal`'s violation.
        match solve_lp_2d(&projected, plane.normal, max_speed) {
            Ok(v) => {
                let new_distance = plane.normal.dot(plane.point - v);
                if new_distance > distance {
                    distance = new_distance;
                    result = v;
                }
            }
            Err(_) => {
                // Sub-LP also infeasible: leave the result/distance untouched
                // and continue to the next plane.
            }
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() < tol
    }

    #[test]
    fn lp_2d_with_no_constraints_returns_preferred_clamped_to_max_speed() {
        // Empty constraint set; preferred velocity inside the speed circle
        // returns unchanged.
        let result = solve_lp_2d(&[], Vec2::new(1.0, 2.0), 5.0).expect("feasible");
        assert!(approx_eq(result.x, 1.0, 1e-6));
        assert!(approx_eq(result.y, 2.0, 1e-6));

        // Preferred outside the speed circle is clamped to the boundary.
        let result = solve_lp_2d(&[], Vec2::new(10.0, 0.0), 5.0).expect("feasible");
        assert!(approx_eq(result.x, 5.0, 1e-6));
        assert!(approx_eq(result.y, 0.0, 1e-6));
    }

    #[test]
    fn lp_2d_with_satisfiable_constraint_returns_preferred() {
        // One half-plane: y >= 0, preferred at (1, 2). Returns unchanged.
        let planes = vec![OrcaPlane {
            point: Vec2::new(0.0, 0.0),
            normal: Vec2::new(0.0, 1.0),
        }];
        let result = solve_lp_2d(&planes, Vec2::new(1.0, 2.0), 5.0).expect("feasible");
        assert!(approx_eq(result.x, 1.0, 1e-6));
        assert!(approx_eq(result.y, 2.0, 1e-6));
    }

    #[test]
    fn lp_2d_with_violating_constraint_projects_onto_boundary() {
        // Half-plane y >= 0, preferred at (1, -2). The optimum is the
        // perpendicular projection (1, 0).
        let planes = vec![OrcaPlane {
            point: Vec2::new(0.0, 0.0),
            normal: Vec2::new(0.0, 1.0),
        }];
        let result = solve_lp_2d(&planes, Vec2::new(1.0, -2.0), 5.0).expect("feasible");
        assert!(approx_eq(result.x, 1.0, 1e-4));
        assert!(approx_eq(result.y, 0.0, 1e-4));
    }

    #[test]
    fn lp_2d_with_conflicting_constraints_returns_err() {
        // y >= 5 and y <= -5 are mutually exclusive.
        let planes = vec![
            OrcaPlane {
                point: Vec2::new(0.0, 5.0),
                normal: Vec2::new(0.0, 1.0),
            },
            OrcaPlane {
                point: Vec2::new(0.0, -5.0),
                normal: Vec2::new(0.0, -1.0),
            },
        ];
        match solve_lp_2d(&planes, Vec2::new(0.0, 0.0), 10.0) {
            Err(_) => {} // expected
            Ok(v) => panic!("expected infeasibility, got {v:?}"),
        }
    }

    #[test]
    fn lp_3d_finds_safest_velocity_for_infeasible_set() {
        // Construct two opposing half-planes that cannot both be satisfied;
        // the 3D LP returns a velocity that minimizes the maximum violation.
        // Both planes push toward y=0 from opposite sides at y=+/-1.
        let planes = vec![
            OrcaPlane {
                point: Vec2::new(0.0, 1.0),
                normal: Vec2::new(0.0, 1.0),
            },
            OrcaPlane {
                point: Vec2::new(0.0, -1.0),
                normal: Vec2::new(0.0, -1.0),
            },
        ];
        // 2D LP must fail.
        let err = solve_lp_2d(&planes, Vec2::ZERO, 10.0).expect_err("expected infeasibility");
        let safest = solve_lp_3d_fallback(&planes, err, 10.0);
        // The safest velocity minimizes max(|y - 1|, |y + 1|) which is best at
        // y = 0 (the midpoint).
        assert!(
            approx_eq(safest.y, 0.0, 1e-3),
            "expected y near 0, got {safest:?}"
        );
    }
}
