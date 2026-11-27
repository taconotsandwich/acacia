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
