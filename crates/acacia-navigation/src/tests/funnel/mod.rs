use super::*;

fn walk(start: Vec2, goal: Vec2, portals: &[[Vec2; 2]]) -> Vec<FunnelCorner> {
    let mut out = vec![FunnelCorner {
        position: Vec2::splat(99.0),
        portal: Some(99),
    }];
    funnel_walk(start, goal, portals, &mut out);
    out
}

fn corner(x: f32, y: f32, portal: Option<usize>) -> FunnelCorner {
    FunnelCorner {
        position: Vec2::new(x, y),
        portal,
    }
}

#[test]
fn no_portals_walk_straight_to_the_goal() {
    let corners = walk(Vec2::ZERO, Vec2::new(3.0, 4.0), &[]);
    assert_eq!(
        corners,
        vec![corner(0.0, 0.0, None), corner(3.0, 4.0, None)]
    );
}

#[test]
fn straight_corridor_has_no_corners() {
    // Travelling +Y, so each portal's left end is at -X.
    let portals = [1.0, 2.0, 3.0].map(|y| [Vec2::new(-1.0, y), Vec2::new(1.0, y)]);
    let corners = walk(Vec2::ZERO, Vec2::new(0.0, 4.0), &portals);
    assert_eq!(
        corners,
        vec![corner(0.0, 0.0, None), corner(0.0, 4.0, None)]
    );
}

#[test]
fn bend_emits_the_inner_corner_with_its_portal() {
    // North through y = 2 between x = 0 and 2, then east through x = 2
    // between y = 2 and 4. The path turns around (2, 2).
    let portals = [
        [Vec2::new(0.0, 2.0), Vec2::new(2.0, 2.0)],
        [Vec2::new(2.0, 4.0), Vec2::new(2.0, 2.0)],
    ];
    let corners = walk(Vec2::new(1.0, 0.5), Vec2::new(3.5, 3.5), &portals);
    assert_eq!(
        corners,
        vec![
            corner(1.0, 0.5, None),
            corner(2.0, 2.0, Some(1)),
            corner(3.5, 3.5, None),
        ]
    );
}

#[test]
fn signed_area_is_positive_clockwise_and_zero_when_collinear() {
    let a = Vec2::ZERO;
    let b = Vec2::new(1.0, 0.0);
    assert_eq!(signed_area_2d(a, b, Vec2::new(0.0, -1.0)), 1.0);
    assert_eq!(signed_area_2d(a, b, Vec2::new(0.0, 1.0)), -1.0);
    assert_eq!(signed_area_2d(a, b, Vec2::new(2.0, 0.0)), 0.0);
}
