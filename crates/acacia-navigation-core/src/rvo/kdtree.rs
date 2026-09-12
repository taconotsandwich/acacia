use glam::Vec2;
use kiddo::{ImmutableKdTree, SquaredEuclidean};

pub(crate) struct KdTree2D {
    tree: ImmutableKdTree<f32, 2>,
    positions: Vec<(Vec2, usize)>,
}

impl KdTree2D {
    pub(crate) fn build(positions: &[(Vec2, usize)]) -> Self {
        let points: Vec<_> = positions.iter().map(|(p, _)| p.to_array()).collect();
        Self {
            tree: ImmutableKdTree::new_from_slice(&points)
                .expect("agent count fits generated item indices"),
            positions: positions.to_vec(),
        }
    }

    pub(crate) fn query_radius(
        &self,
        query: Vec2,
        radius: f32,
        max_count: usize,
        exclude_index: usize,
    ) -> Vec<(usize, f32)> {
        if max_count == 0 || radius <= 0.0 || self.positions.is_empty() {
            return Vec::new();
        }
        let radius_sq = radius * radius;
        let mut hits = Vec::new();
        self.tree
            .query(&query.to_array())
            .within::<SquaredEuclidean<f32>>(radius_sq)
            .unsorted()
            .visit(|hit| {
                let (point, index) = self.positions[hit.item as usize];
                let d2 = (point - query).length_squared();
                if index != exclude_index && d2 <= radius_sq {
                    hits.push((index, d2.sqrt()));
                }
            });
        hits.sort_by(|a, b| {
            a.1.partial_cmp(&b.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        });
        hits.truncate(max_count);
        hits
    }
}

#[cfg(test)]
#[path = "../tests/rvo/kdtree/mod.rs"]
mod tests;
