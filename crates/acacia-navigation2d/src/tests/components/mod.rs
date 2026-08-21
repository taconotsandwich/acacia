use super::*;

#[test]
fn remaining_distance_sums_remaining_2d_segments() {
    let agent = NavMeshAgent2D {
        path: NavPath2D::new(
            vec![
                Vec2::ZERO,
                Vec2::new(3.0, 0.0),
                Vec2::new(3.0, 4.0),
                Vec2::new(6.0, 8.0),
            ],
            true,
            12.0,
        ),
        waypoint_index: 1,
        ..Default::default()
    };

    assert!((agent.remaining_distance() - 9.0).abs() < 1e-5);
}
