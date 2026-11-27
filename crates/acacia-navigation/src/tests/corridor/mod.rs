use super::*;

/// Undirected weighted graph as an edge list; the cost of an edge is the
/// cost of stepping into either end.
fn graph(edges: &[(u32, u32, f32)]) -> impl FnMut(u32, &mut Vec<(u32, f32)>) + '_ {
    move |node, out| {
        for &(a, b, cost) in edges {
            if a == node {
                out.push((b, cost));
            } else if b == node {
                out.push((a, cost));
            }
        }
    }
}

fn no_heuristic(_: u32) -> f32 {
    0.0
}

#[test]
fn two_connected_nodes_form_a_corridor() {
    let corridor =
        find_corridor(0, 1, 2, graph(&[(0, 1, 1.5)]), no_heuristic).expect("the goal is reachable");
    assert_eq!(corridor.polygons, vec![0, 1]);
    assert_eq!(corridor.cost, 1.5);
}

#[test]
fn start_equal_to_goal_is_a_one_node_corridor() {
    let corridor = find_corridor(3, 3, 4, graph(&[]), no_heuristic).expect("start is the goal");
    assert_eq!(corridor.polygons, vec![3]);
    assert_eq!(corridor.cost, 0.0);
}

#[test]
fn unreachable_goal_is_none() {
    let corridor = find_corridor(0, 3, 4, graph(&[(0, 1, 1.0), (2, 3, 1.0)]), no_heuristic);
    assert_eq!(corridor, None);
}

#[test]
fn omitted_neighbours_are_never_entered() {
    // 0 - 1 - 2 is the only route, and 1 is impassable: the closure leaves
    // it out, as a caller does for a zero-cost area.
    let mut visited = Vec::new();
    let corridor = find_corridor(
        0,
        2,
        3,
        |node, out| {
            visited.push(node);
            if node == 1 {
                out.push((2, 1.0));
            }
        },
        no_heuristic,
    );
    assert_eq!(corridor, None);
    assert_eq!(visited, vec![0]);
}

#[test]
fn cheaper_detour_wins_over_fewer_steps() {
    // Direct 0 -> 3 costs 10; the detour 0 -> 1 -> 2 -> 3 costs 3.
    let edges = [(0, 3, 10.0), (0, 1, 1.0), (1, 2, 1.0), (2, 3, 1.0)];
    let corridor =
        find_corridor(0, 3, 4, graph(&edges), no_heuristic).expect("the goal is reachable");
    assert_eq!(corridor.polygons, vec![0, 1, 2, 3]);
    assert_eq!(corridor.cost, 3.0);
}

#[test]
fn admissible_heuristic_keeps_the_cheapest_corridor() {
    // Nodes on a line at x = index; the heuristic is the distance to node 3.
    let edges = [(0, 3, 10.0), (0, 1, 1.0), (1, 2, 1.0), (2, 3, 1.0)];
    let corridor = find_corridor(0, 3, 4, graph(&edges), |node| 3.0 - node as f32)
        .expect("the goal is reachable");
    assert_eq!(corridor.polygons, vec![0, 1, 2, 3]);
    assert_eq!(corridor.cost, 3.0);
}

#[test]
fn ids_from_max_nodes_up_are_ignored() {
    assert_eq!(
        find_corridor(0, 4, 4, graph(&[(0, 4, 1.0)]), no_heuristic),
        None
    );
    assert_eq!(
        find_corridor(4, 0, 4, graph(&[(0, 4, 1.0)]), no_heuristic),
        None
    );
    // A route through node 9 is out of bounds; the in-bounds route wins.
    let edges = [(0, 9, 0.5), (9, 2, 0.5), (0, 1, 2.0), (1, 2, 2.0)];
    let corridor =
        find_corridor(0, 2, 3, graph(&edges), no_heuristic).expect("the goal is reachable");
    assert_eq!(corridor.polygons, vec![0, 1, 2]);
    assert_eq!(corridor.cost, 4.0);
}
