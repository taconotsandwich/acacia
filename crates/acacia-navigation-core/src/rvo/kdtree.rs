//! 2D kd-tree for RVO neighbor queries. Static (rebuild-per-tick), not
//! incremental.
//!
//! The simulation calls [`KdTree2D::build`] once at the top of each `step()`
//! with the current agent positions, then issues one [`KdTree2D::query_radius`]
//! per agent to retrieve neighbors. Total cost per tick is `O(n log n)` for
//! the build plus `O(n * (log n + k))` for the queries, where `k` is the
//! per-agent neighbor count -- a meaningful win over the previous `O(n^2)`
//! pairwise scan once `n` grows beyond a few hundred agents.
//!
//! The tree is deliberately minimal:
//! * Median-split on alternating X / Z axes (axis index `0` = X, `1` = Z;
//!   the agents live on the XZ plane and we project Z onto `Vec2::y` per
//!   the rest of the RVO module).
//! * Each node carries a back-reference to the originating agent index so
//!   the LP can look up the rest of the agent's state.
//! * Build is non-recursive only in the sense that it's an iterative
//!   selection over slices; the construction itself uses recursion with a
//!   depth bounded by `log2(n)`, well below any practical stack limit.
//! * Queries return hits in ascending-distance order (ties broken by agent
//!   index ascending) so the caller can feed ORCA's half-plane builder a
//!   deterministic ordering. This mirrors the brute-force sweep's stable
//!   sort and keeps existing snapshot tests byte-identical.

use glam::Vec2;

/// Static 2D kd-tree over agent positions. Construct with [`Self::build`]
/// and query with [`Self::query_radius`].
pub(crate) struct KdTree2D {
    nodes: Vec<Node>,
    /// Index into `nodes` of the root node, or `None` when the tree is
    /// empty.
    root: Option<usize>,
}

struct Node {
    point: Vec2,
    /// Back-reference into the originating `(positions, agent_index)`
    /// array. The caller uses this to look up the rest of the agent state
    /// after a query returns.
    agent_index: usize,
    left: Option<usize>,
    right: Option<usize>,
    /// Splitting axis: `0` = X (Vec2::x), `1` = Z (Vec2::y).
    axis: u8,
}

impl KdTree2D {
    /// Construct a balanced kd-tree from the given `(position, agent_index)`
    /// pairs. The input slice is consumed conceptually: callers should pass
    /// a freshly collected snapshot. Build cost is `O(n log n)`.
    pub(crate) fn build(positions: &[(Vec2, usize)]) -> Self {
        let mut nodes: Vec<Node> = Vec::with_capacity(positions.len());
        let mut work: Vec<(Vec2, usize)> = positions.to_vec();
        let root = if work.is_empty() {
            None
        } else {
            let len = work.len();
            Some(Self::build_subtree(&mut nodes, &mut work[..len], 0))
        };
        Self { nodes, root }
    }

    /// Find agent indices within `radius` of `query`, capped at `max_count`.
    /// Returned as `(agent_index, distance)` pairs in ascending distance
    /// order, with ties broken by agent index ascending. The `exclude_index`
    /// is omitted from the result -- callers pass the querying agent's own
    /// index so a self-hit at distance 0 is filtered.
    ///
    /// Returns an empty `Vec` when the tree is empty or the radius is
    /// non-positive.
    pub(crate) fn query_radius(
        &self,
        query: Vec2,
        radius: f32,
        max_count: usize,
        exclude_index: usize,
    ) -> Vec<(usize, f32)> {
        if max_count == 0 || radius <= 0.0 {
            return Vec::new();
        }
        let Some(root) = self.root else {
            return Vec::new();
        };
        let radius_sq = radius * radius;
        let mut hits: Vec<(usize, f32)> = Vec::new();
        self.collect(root, query, radius_sq, exclude_index, &mut hits);
        // Stable sort: primary key distance ascending, secondary key
        // agent index ascending. Using a total ordering keyed on the
        // bit-pattern-safe `partial_cmp` keeps NaN-free inputs deterministic.
        hits.sort_by(|a, b| {
            a.1.partial_cmp(&b.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        });
        hits.truncate(max_count);
        hits
    }

    fn build_subtree(nodes: &mut Vec<Node>, slice: &mut [(Vec2, usize)], depth: u32) -> usize {
        // `slice.len() >= 1` is an invariant of the caller: only non-empty
        // slices reach here. This is enforced by the recursive split below
        // (we never recurse into an empty half).
        debug_assert!(!slice.is_empty());

        let axis = (depth % 2) as u8;
        // Median-of-N partition via `select_nth_unstable_by`. This runs in
        // O(n) expected time and yields a balanced tree without the cost
        // of a full sort.
        let mid = slice.len() / 2;
        let key = |p: &(Vec2, usize)| if axis == 0 { p.0.x } else { p.0.y };
        slice.select_nth_unstable_by(mid, |a, b| {
            key(a)
                .partial_cmp(&key(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let (point, agent_index) = slice[mid];

        // Reserve our slot before recursing so child indices are correct.
        let my_index = nodes.len();
        nodes.push(Node {
            point,
            agent_index,
            left: None,
            right: None,
            axis,
        });

        // Split into left (strictly less than median by position) and
        // right (everything after the median).
        let (left_slice, right_slice) = slice.split_at_mut(mid);
        // `right_slice[0]` is the median; skip it.
        let right_slice = &mut right_slice[1..];

        let left_child = if !left_slice.is_empty() {
            Some(Self::build_subtree(nodes, left_slice, depth + 1))
        } else {
            None
        };
        let right_child = if !right_slice.is_empty() {
            Some(Self::build_subtree(nodes, right_slice, depth + 1))
        } else {
            None
        };
        nodes[my_index].left = left_child;
        nodes[my_index].right = right_child;
        my_index
    }

    fn collect(
        &self,
        node_idx: usize,
        query: Vec2,
        radius_sq: f32,
        exclude_index: usize,
        hits: &mut Vec<(usize, f32)>,
    ) {
        let node = &self.nodes[node_idx];
        // Test this node.
        if node.agent_index != exclude_index {
            let d2 = (node.point - query).length_squared();
            if d2 <= radius_sq {
                hits.push((node.agent_index, d2.sqrt()));
            }
        }
        // Decide which child the query lies on the same side of.
        let (q_coord, p_coord) = if node.axis == 0 {
            (query.x, node.point.x)
        } else {
            (query.y, node.point.y)
        };
        let diff = q_coord - p_coord;
        let (near, far) = if diff < 0.0 {
            (node.left, node.right)
        } else {
            (node.right, node.left)
        };
        if let Some(near_idx) = near {
            self.collect(near_idx, query, radius_sq, exclude_index, hits);
        }
        // Recurse into the far subtree only if the splitting plane is
        // within `radius` of the query. `diff * diff` is the squared
        // perpendicular distance from the query to the plane.
        if let Some(far_idx) = far {
            if diff * diff <= radius_sq {
                self.collect(far_idx, query, radius_sq, exclude_index, hits);
            }
        }
    }
}

#[cfg(test)]
mod tests {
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
        let positions: Vec<(Vec2, usize)> =
            (0..10).map(|i| (Vec2::new(i as f32, 0.0), i)).collect();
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
}
