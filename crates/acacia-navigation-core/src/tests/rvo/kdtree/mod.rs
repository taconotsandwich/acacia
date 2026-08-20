use super::*;

#[test]
fn empty_tree_query_returns_empty() {
    let tree = KdTree2D::build(&[]);
    let result = tree.query_radius(Vec2::ZERO, 10.0, 8, usize::MAX);
    assert!(result.is_empty());
}

#[test]
fn single_agent_tree_query_returns_self_or_empty_with_exclude() {
    let tree = KdTree2D::build(&[(Vec2::new(1.0, 2.0), 0)]);
    // Without exclude we get the single agent.
    let result = tree.query_radius(Vec2::new(1.0, 2.0), 1.0, 8, usize::MAX);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].0, 0);
    assert!((result[0].1 - 0.0).abs() < 1e-6);

    // With exclude on the only present agent we get nothing.
    let result = tree.query_radius(Vec2::new(1.0, 2.0), 1.0, 8, 0);
    assert!(result.is_empty());
}

#[test]
fn query_returns_neighbors_in_ascending_distance_order() {
    // Place agents at known distances from the origin.
    let positions = vec![
        (Vec2::new(3.0, 0.0), 0), // distance 3
        (Vec2::new(0.0, 1.0), 1), // distance 1
        (Vec2::new(2.0, 0.0), 2), // distance 2
        (Vec2::new(0.0, 5.0), 3), // distance 5 (out of radius)
    ];
    let tree = KdTree2D::build(&positions);
    let result = tree.query_radius(Vec2::ZERO, 4.0, 8, usize::MAX);
    // Expect agents 1, 2, 0 in that order; agent 3 is outside radius.
    let indices: Vec<usize> = result.iter().map(|&(i, _)| i).collect();
    assert_eq!(indices, vec![1, 2, 0]);
    // Distances should be monotonically non-decreasing.
    for w in result.windows(2) {
        assert!(w[0].1 <= w[1].1);
    }
}

#[test]
fn query_respects_max_count_limit() {
    let positions: Vec<(Vec2, usize)> = (0..10).map(|i| (Vec2::new(i as f32, 0.0), i)).collect();
    let tree = KdTree2D::build(&positions);
    // All 10 agents are within radius 20.0; cap at 3.
    let result = tree.query_radius(Vec2::ZERO, 20.0, 3, usize::MAX);
    assert_eq!(result.len(), 3);
    // The closest three to (0,0) are agents 0, 1, 2.
    let indices: Vec<usize> = result.iter().map(|&(i, _)| i).collect();
    assert_eq!(indices, vec![0, 1, 2]);
}

#[test]
fn query_excludes_self_index() {
    let positions = vec![
        (Vec2::new(0.0, 0.0), 7),
        (Vec2::new(1.0, 0.0), 3),
        (Vec2::new(2.0, 0.0), 5),
    ];
    let tree = KdTree2D::build(&positions);
    // Querying from agent 7's own position with exclude_index=7 should
    // not return agent 7 even though it's at distance 0.
    let result = tree.query_radius(Vec2::ZERO, 10.0, 8, 7);
    let indices: Vec<usize> = result.iter().map(|&(i, _)| i).collect();
    assert!(!indices.contains(&7));
    // The other two should still come back, ordered by distance.
    assert_eq!(indices, vec![3, 5]);
}

#[test]
fn tied_distances_break_on_agent_index_ascending() {
    // Four agents at the four cardinal points; querying from origin
    // they all sit at distance 1.0. The result must list them in
    // ascending agent-index order.
    let positions = vec![
        (Vec2::new(1.0, 0.0), 11),
        (Vec2::new(-1.0, 0.0), 4),
        (Vec2::new(0.0, 1.0), 22),
        (Vec2::new(0.0, -1.0), 9),
    ];
    let tree = KdTree2D::build(&positions);
    let result = tree.query_radius(Vec2::ZERO, 2.0, 8, usize::MAX);
    let indices: Vec<usize> = result.iter().map(|&(i, _)| i).collect();
    assert_eq!(indices, vec![4, 9, 11, 22]);
    for hit in &result {
        assert!((hit.1 - 1.0).abs() < 1e-5);
    }
}
