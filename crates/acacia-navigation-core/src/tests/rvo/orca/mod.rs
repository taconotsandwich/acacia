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
        AgentKinematics {
            position: Vec2::new(-2.0, 0.0),
            velocity: Vec2::new(2.0, 0.0),
            radius: 0.5,
        },
        AgentKinematics {
            position: Vec2::new(2.0, 0.0),
            velocity: Vec2::new(-2.0, 0.0),
            radius: 0.5,
        },
        1.5, // time horizon
        0.5, // share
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
