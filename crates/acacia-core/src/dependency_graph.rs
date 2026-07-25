use std::cmp::Reverse;
use std::collections::BinaryHeap;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DependencyGraph {
    prerequisites: Vec<Vec<usize>>,
    dependents: Vec<Vec<usize>>,
    prerequisite_counts: Vec<usize>,
}

impl DependencyGraph {
    pub fn try_from_edges(
        node_count: usize,
        edges: impl IntoIterator<Item = (usize, usize)>,
    ) -> Result<Self, DependencyGraphError> {
        let mut prerequisites = vec![Vec::new(); node_count];
        let mut dependents = vec![Vec::new(); node_count];

        for (prerequisite, dependent) in edges {
            if prerequisite >= node_count {
                return Err(DependencyGraphError::NodeOutOfBounds {
                    node: prerequisite,
                    node_count,
                });
            }
            if dependent >= node_count {
                return Err(DependencyGraphError::NodeOutOfBounds {
                    node: dependent,
                    node_count,
                });
            }
            if prerequisite == dependent {
                return Err(DependencyGraphError::SelfDependency { node: prerequisite });
            }
            prerequisites[dependent].push(prerequisite);
            dependents[prerequisite].push(dependent);
        }

        for nodes in prerequisites.iter_mut().chain(dependents.iter_mut()) {
            nodes.sort_unstable();
            nodes.dedup();
        }
        let prerequisite_counts = prerequisites.iter().map(Vec::len).collect();

        Ok(Self {
            prerequisites,
            dependents,
            prerequisite_counts,
        })
    }

    pub fn prerequisites(&self, node: usize) -> &[usize] {
        &self.prerequisites[node]
    }

    pub fn dependents(&self, node: usize) -> &[usize] {
        &self.dependents[node]
    }

    pub fn prerequisite_count(&self, node: usize) -> usize {
        self.prerequisite_counts[node]
    }

    pub fn initial_prerequisite_counts(&self) -> Vec<usize> {
        self.prerequisite_counts.clone()
    }

    pub fn len(&self) -> usize {
        self.prerequisites.len()
    }

    pub fn is_empty(&self) -> bool {
        self.prerequisites.is_empty()
    }

    pub fn topological_order(&self) -> Result<Vec<usize>, DependencyGraphError> {
        let mut remaining = self.initial_prerequisite_counts();
        let mut ready = BinaryHeap::new();
        for (node, count) in remaining.iter().enumerate() {
            if *count == 0 {
                ready.push(Reverse(node));
            }
        }

        let mut order = Vec::with_capacity(self.len());
        while let Some(Reverse(node)) = ready.pop() {
            order.push(node);
            for &dependent in self.dependents(node) {
                remaining[dependent] = remaining[dependent]
                    .checked_sub(1)
                    .expect("dependency graph counts each edge exactly once");
                if remaining[dependent] == 0 {
                    ready.push(Reverse(dependent));
                }
            }
        }

        if order.len() == self.len() {
            return Ok(order);
        }
        let blocked = remaining
            .into_iter()
            .enumerate()
            .filter_map(|(node, count)| (count != 0).then_some(node))
            .collect();
        Err(DependencyGraphError::Cycle { blocked })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum DependencyGraphError {
    #[error("dependency graph node {node} is outside its {node_count}-node range")]
    NodeOutOfBounds { node: usize, node_count: usize },
    #[error("dependency graph node {node} depends on itself")]
    SelfDependency { node: usize },
    #[error("dependency graph contains a cycle blocking nodes {blocked:?}")]
    Cycle { blocked: Vec<usize> },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_are_canonical_and_duplicate_edges_count_once() {
        let graph =
            DependencyGraph::try_from_edges(4, [(2, 3), (0, 3), (2, 3), (0, 2), (0, 1)]).unwrap();

        assert_eq!(graph.prerequisites(3), [0, 2]);
        assert_eq!(graph.dependents(0), [1, 2, 3]);
        assert_eq!(graph.prerequisite_count(3), 2);
        assert_eq!(graph.topological_order().unwrap(), [0, 1, 2, 3]);
    }

    #[test]
    fn invalid_node_and_self_dependency_are_rejected() {
        assert_eq!(
            DependencyGraph::try_from_edges(2, [(2, 0)]),
            Err(DependencyGraphError::NodeOutOfBounds {
                node: 2,
                node_count: 2,
            })
        );
        assert_eq!(
            DependencyGraph::try_from_edges(2, [(1, 1)]),
            Err(DependencyGraphError::SelfDependency { node: 1 })
        );
    }

    #[test]
    fn topological_order_is_deterministic_and_reports_blocked_nodes() {
        let diamond = DependencyGraph::try_from_edges(4, [(0, 2), (0, 1), (2, 3), (1, 3)]).unwrap();
        assert_eq!(diamond.topological_order().unwrap(), [0, 1, 2, 3]);

        let cycle = DependencyGraph::try_from_edges(4, [(0, 1), (1, 0), (1, 2)]).unwrap();
        assert_eq!(
            cycle.topological_order(),
            Err(DependencyGraphError::Cycle {
                blocked: vec![0, 1, 2],
            })
        );
    }
}
