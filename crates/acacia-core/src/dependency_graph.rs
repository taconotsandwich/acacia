use std::collections::BTreeSet;

use thiserror::Error;

/// A deterministic dependency graph whose nodes are identified by dense indices.
///
/// An edge `(from, to)` means that `to` cannot become ready until `from` has
/// completed. Duplicate edges are collapsed and adjacency lists are ordered by
/// node index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DependencyGraph {
    dependencies: Vec<Vec<usize>>,
    dependents: Vec<Vec<usize>>,
    in_degrees: Vec<usize>,
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum DependencyGraphError {
    #[error(
        "dependency edge {from} -> {to} references a node outside graph with {node_count} nodes"
    )]
    NodeOutOfBounds {
        from: usize,
        to: usize,
        node_count: usize,
    },
    #[error("dependency graph cannot be ordered; unresolved nodes: {unresolved_nodes:?}")]
    Cycle { unresolved_nodes: Vec<usize> },
}

impl DependencyGraph {
    /// Builds a graph for `node_count` nodes from directed dependency edges.
    pub fn new(
        node_count: usize,
        edges: impl IntoIterator<Item = (usize, usize)>,
    ) -> Result<Self, DependencyGraphError> {
        let mut dependencies = vec![BTreeSet::new(); node_count];
        let mut dependents = vec![BTreeSet::new(); node_count];

        for (from, to) in edges {
            if from >= node_count || to >= node_count {
                return Err(DependencyGraphError::NodeOutOfBounds {
                    from,
                    to,
                    node_count,
                });
            }

            if dependencies[to].insert(from) {
                dependents[from].insert(to);
            }
        }

        let dependencies: Vec<Vec<usize>> = dependencies
            .into_iter()
            .map(|nodes| nodes.into_iter().collect())
            .collect();
        let dependents: Vec<Vec<usize>> = dependents
            .into_iter()
            .map(|nodes| nodes.into_iter().collect())
            .collect();
        let in_degrees = dependencies.iter().map(Vec::len).collect();

        Ok(Self {
            dependencies,
            dependents,
            in_degrees,
        })
    }

    /// Returns the nodes that must complete before `index` can become ready.
    pub fn dependencies(&self, index: usize) -> &[usize] {
        &self.dependencies[index]
    }

    /// Returns the nodes that wait for `index` to complete.
    pub fn dependents(&self, index: usize) -> &[usize] {
        &self.dependents[index]
    }

    /// Returns the number of dependencies of `index`.
    pub fn in_degree(&self, index: usize) -> usize {
        self.in_degrees[index]
    }

    /// Returns a copy of the in-degree counters for a scheduler to mutate.
    pub fn initial_in_degrees(&self) -> Vec<usize> {
        self.in_degrees.clone()
    }

    /// Returns a stable topological order, choosing the lowest ready index first.
    pub fn topological_order(&self) -> Result<Vec<usize>, DependencyGraphError> {
        let mut remaining = self.initial_in_degrees();
        let mut ready: BTreeSet<usize> = remaining
            .iter()
            .enumerate()
            .filter_map(|(index, count)| (*count == 0).then_some(index))
            .collect();
        let mut order = Vec::with_capacity(self.len());

        while let Some(index) = ready.iter().next().copied() {
            ready.remove(&index);
            order.push(index);

            for &dependent in self.dependents(index) {
                remaining[dependent] -= 1;
                if remaining[dependent] == 0 {
                    ready.insert(dependent);
                }
            }
        }

        if order.len() == self.len() {
            return Ok(order);
        }

        let unresolved_nodes = remaining
            .into_iter()
            .enumerate()
            .filter_map(|(index, count)| (count != 0).then_some(index))
            .collect();
        Err(DependencyGraphError::Cycle { unresolved_nodes })
    }

    pub fn len(&self) -> usize {
        self.dependencies.len()
    }

    pub fn is_empty(&self) -> bool {
        self.dependencies.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_orders_dependencies_deterministically() {
        let graph = DependencyGraph::new(5, [(0, 3), (2, 3), (1, 4), (0, 3)]).unwrap();

        assert_eq!(graph.dependencies(3), &[0, 2]);
        assert_eq!(graph.dependents(0), &[3]);
        assert_eq!(graph.in_degree(3), 2);
        assert_eq!(graph.topological_order().unwrap(), vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn graph_reports_out_of_bounds_edges() {
        assert_eq!(
            DependencyGraph::new(2, [(2, 0)]),
            Err(DependencyGraphError::NodeOutOfBounds {
                from: 2,
                to: 0,
                node_count: 2,
            })
        );
    }

    #[test]
    fn graph_reports_unresolved_cycle_nodes() {
        let graph = DependencyGraph::new(4, [(0, 1), (1, 2), (2, 1), (2, 3)]).unwrap();

        assert_eq!(
            graph.topological_order(),
            Err(DependencyGraphError::Cycle {
                unresolved_nodes: vec![1, 2, 3],
            })
        );
    }

    #[test]
    fn empty_graph_has_an_empty_order() {
        let graph = DependencyGraph::new(0, []).unwrap();

        assert!(graph.is_empty());
        assert_eq!(graph.topological_order().unwrap(), Vec::<usize>::new());
    }
}
