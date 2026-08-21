use super::*;

fn ccw_square(cx: f32, cz: f32, half: f32) -> Vec<Vec2> {
    vec![
        Vec2::new(cx - half, cz - half),
        Vec2::new(cx + half, cz - half),
        Vec2::new(cx + half, cz + half),
        Vec2::new(cx - half, cz + half),
    ]
}

#[test]
fn subtract_disjoint_keeps_polygon() {
    let poly = ccw_square(0.0, 0.0, 1.0);
    let obstacle = ccw_square(5.0, 5.0, 1.0);
    let pieces = subtract_obstacle_from_polygon(&poly, &obstacle);
    // For disjoint shapes, the slab algorithm produces a single
    // piece equal to the input polygon (one obstacle edge wraps
    // the polygon, others contribute empty slabs).
    assert_eq!(pieces.len(), 1, "expected one piece, got {:?}", pieces);
    // Compare areas as a robust equality check (vertex order may
    // start at a different index after the clip walk).
    let in_area = polygon_area_ccw(&poly).abs();
    let out_area = polygon_area_ccw(&pieces[0]).abs();
    assert!(
        (in_area - out_area).abs() < 1e-3,
        "disjoint subtract should preserve area, got {} vs {}",
        out_area,
        in_area
    );
}

#[test]
fn subtract_contained_returns_empty() {
    let poly = ccw_square(0.0, 0.0, 1.0);
    let obstacle = ccw_square(0.0, 0.0, 5.0);
    let pieces = subtract_obstacle_from_polygon(&poly, &obstacle);
    assert!(pieces.is_empty());
}

#[test]
fn subtract_identical_polygon_returns_empty() {
    // Polygon coincident with obstacle: every slab is empty
    // because the polygon vertices lie exactly on the obstacle
    // edges. Verifies the degenerate case that the SAT-overlap
    // pre-filter would otherwise pass through.
    let poly = ccw_square(0.0, 0.0, 1.0);
    let obstacle = ccw_square(0.0, 0.0, 1.0);
    let pieces = subtract_obstacle_from_polygon(&poly, &obstacle);
    assert!(pieces.is_empty(), "coincident shapes should yield no piece");
}

#[test]
fn subtract_centered_obstacle_produces_ring_of_four() {
    // Polygon: 10x10 square. Obstacle: 2x2 centered. Expect 4
    // convex slabs forming a ring around the obstacle.
    let poly = ccw_square(0.0, 0.0, 5.0);
    let obstacle = ccw_square(0.0, 0.0, 1.0);
    let pieces = subtract_obstacle_from_polygon(&poly, &obstacle);
    assert_eq!(
        pieces.len(),
        4,
        "expected 4 ring slabs, got {}: {:?}",
        pieces.len(),
        pieces
    );
    // None of the pieces should contain the obstacle center.
    for piece in &pieces {
        assert!(
            !point_inside_ccw_polygon(Vec2::new(0.0, 0.0), piece),
            "ring slab should not contain obstacle center: {:?}",
            piece
        );
    }
}

/// Local helper: strict point-in-CCW-convex-polygon test used by
/// the test module to verify slab containment / exclusion.
fn point_inside_ccw_polygon(p: Vec2, poly: &[Vec2]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        if cross <= 1e-5 {
            return false;
        }
    }
    true
}

#[test]
fn subtract_corner_obstacle_produces_l_shape() {
    // Polygon: 10x10 (-5..5). Obstacle: 4x4 at corner (3..5, 3..5).
    let poly = ccw_square(0.0, 0.0, 5.0);
    let obstacle = vec![
        Vec2::new(3.0, 3.0),
        Vec2::new(5.0, 3.0),
        Vec2::new(5.0, 5.0),
        Vec2::new(3.0, 5.0),
    ];
    let pieces = subtract_obstacle_from_polygon(&poly, &obstacle);
    // 4 candidate slabs; the slab "outside the (3,3)->(5,3) edge"
    // (i.e. below z=3) and the slab "outside the (5,3)->(5,5) edge"
    // (i.e. left of x=5 ... wait, that's actually the wrong side for
    // a CCW obstacle). For the (5,5)->(3,5) edge (top), outside is
    // above z=5 -> outside polygon -> empty. For the (3,5)->(3,3)
    // edge (left), outside is left of x=3 -> non-empty. Expect
    // exactly 2 non-empty slabs.
    assert!(
        !pieces.is_empty(),
        "L-shape carve must produce at least one slab"
    );
    let area: f32 = pieces.iter().map(|p| polygon_area_ccw(p).abs()).sum();
    let expected = 10.0 * 10.0 - 2.0 * 2.0;
    assert!(
        (area - expected).abs() < 1e-3,
        "L-shape total area {} expected {}",
        area,
        expected
    );
}

#[test]
fn subtract_multiple_obstacles_compose() {
    let poly = ccw_square(0.0, 0.0, 5.0);
    let o1 = ccw_square(-3.0, -3.0, 1.0);
    let o2 = ccw_square(3.0, 3.0, 1.0);
    let pieces = subtract_obstacles_from_polygon(&poly, &[&o1, &o2]);
    let total_area: f32 = pieces.iter().map(|p| polygon_area_ccw(p).abs()).sum();
    let expected = 10.0 * 10.0 - 2.0 * 2.0 - 2.0 * 2.0;
    assert!(
        (total_area - expected).abs() < 1e-3,
        "two-obstacle subtraction area {} expected {}",
        total_area,
        expected
    );
}

fn polygon_area_ccw(poly: &[Vec2]) -> f32 {
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    let mut acc = 0.0;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        acc += a.x * b.y - b.x * a.y;
    }
    acc * 0.5
}

#[test]
fn clip_half_plane_keeps_only_left_side() {
    let poly = ccw_square(0.0, 0.0, 2.0);
    // Edge along z=0 going from (-3,0) to (3,0). Left side is z > 0.
    let clipped =
        clip_polygon_half_plane(&poly, Vec2::new(-3.0, 0.0), Vec2::new(3.0, 0.0), Side::Left);
    assert!(!clipped.is_empty());
    for v in &clipped {
        assert!(
            v.y >= -1e-3,
            "left-side clip kept vertex with z < 0: {:?}",
            v
        );
    }
}

#[test]
fn subtract_obstacle_outside_polygon_aabb_no_op() {
    let poly = ccw_square(0.0, 0.0, 1.0);
    let obstacle = ccw_square(100.0, 100.0, 1.0);
    let pieces = subtract_obstacle_from_polygon(&poly, &obstacle);
    assert_eq!(pieces.len(), 1);
    let in_area = polygon_area_ccw(&poly).abs();
    let out_area = polygon_area_ccw(&pieces[0]).abs();
    assert!(
        (in_area - out_area).abs() < 1e-3,
        "no-op subtract should preserve area, got {} vs {}",
        out_area,
        in_area
    );
}
