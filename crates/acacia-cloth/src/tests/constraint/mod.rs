use super::*;
use glam::Vec3;

#[test]
fn stretch_constraints_from_single_triangle() {
    let positions = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
    ];
    let indices = vec![0, 1, 2];

    let constraints = generate_stretch_constraints(&indices, &positions);
    assert_eq!(constraints.len(), 3);

    // Check rest lengths
    for c in &constraints {
        let expected = (positions[c.p1] - positions[c.p2]).length();
        assert!((c.rest_length - expected).abs() < 1e-6);
    }
}

#[test]
fn stretch_constraints_deduplicate_shared_edges() {
    // Two triangles sharing edge (1, 2):
    //   Triangle 0: (0, 1, 2)
    //   Triangle 1: (1, 3, 2)
    let positions = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.5, 1.0, 0.0),
        Vec3::new(1.5, 1.0, 0.0),
    ];
    let indices = vec![0, 1, 2, 1, 3, 2];

    let constraints = generate_stretch_constraints(&indices, &positions);
    // 3 edges from first tri + 2 new edges from second tri (edge 1-2 shared) = 5
    assert_eq!(constraints.len(), 5);

    // Verify no duplicate edges
    let mut edge_set = HashSet::new();
    for c in &constraints {
        let key = if c.p1 < c.p2 {
            (c.p1, c.p2)
        } else {
            (c.p2, c.p1)
        };
        assert!(edge_set.insert(key), "duplicate edge: {:?}", key);
    }
}

#[test]
fn bend_constraints_from_shared_edge() {
    // Two coplanar triangles sharing edge (1, 2)
    let positions = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.5, 1.0, 0.0),
        Vec3::new(1.5, 1.0, 0.0),
    ];
    let indices = vec![0, 1, 2, 1, 3, 2];

    let constraints = generate_bend_constraints(&indices, &positions);
    assert_eq!(constraints.len(), 1);

    let c = &constraints[0];
    // Shared edge should be (1, 2), opposites 0 and 3
    let edge = if c.p1 < c.p2 {
        (c.p1, c.p2)
    } else {
        (c.p2, c.p1)
    };
    assert_eq!(edge, (1, 2));
    let mut opp = [c.p3, c.p4];
    opp.sort();
    assert_eq!(opp, [0, 3]);
}

#[test]
fn bend_constraint_rest_angle_for_coplanar_triangles_is_signed_pi() {
    let positions = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.5, 1.0, 0.0),
        Vec3::new(1.5, 1.0, 0.0),
    ];
    let indices = vec![0, 1, 2, 1, 3, 2];

    let constraints = generate_bend_constraints(&indices, &positions);
    assert_eq!(constraints.len(), 1);
    assert!(
        (constraints[0].rest_angle.abs() - std::f32::consts::PI).abs() < 1e-6,
        "expected the signed coplanar angle to be +pi or -pi, got {}",
        constraints[0].rest_angle
    );
}

#[test]
fn bend_constraint_rest_angle_right_angle() {
    // Two triangles at ~90 degrees
    let positions = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.5, 0.0, 1.0), // in XZ plane
        Vec3::new(0.5, 1.0, 0.0), // in XY plane
    ];
    let indices = vec![0, 1, 2, 0, 1, 3];

    let constraints = generate_bend_constraints(&indices, &positions);
    assert_eq!(constraints.len(), 1);
    let angle = constraints[0].rest_angle;
    // Should be approximately pi/2 (90 degrees); sign depends on winding
    assert!(
        (angle.abs() - std::f32::consts::FRAC_PI_2).abs() < 0.2,
        "expected ~pi/2, got {}",
        angle
    );
}

#[test]
fn no_bend_constraints_for_single_triangle() {
    let positions = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
    ];
    let indices = vec![0, 1, 2];

    let constraints = generate_bend_constraints(&indices, &positions);
    assert_eq!(constraints.len(), 0);
}

#[test]
fn quad_mesh_constraints() {
    // A quad: two triangles sharing the diagonal
    //  0---1
    //  |  /|
    //  | / |
    //  |/  |
    //  2---3
    let positions = vec![
        Vec3::new(0.0, 0.0, 0.0),  // 0: top-left
        Vec3::new(1.0, 0.0, 0.0),  // 1: top-right
        Vec3::new(0.0, -1.0, 0.0), // 2: bottom-left
        Vec3::new(1.0, -1.0, 0.0), // 3: bottom-right
    ];
    let indices = vec![
        0, 1, 2, // upper-left triangle
        1, 3, 2, // lower-right triangle
    ];

    let stretch = generate_stretch_constraints(&indices, &positions);
    let bend = generate_bend_constraints(&indices, &positions);

    // 4 outer edges + 1 diagonal = 5 stretch constraints
    assert_eq!(stretch.len(), 5);
    // 1 shared diagonal edge = 1 bend constraint
    assert_eq!(bend.len(), 1);
}
