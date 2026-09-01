use alloc::collections::BTreeSet;
use alloc::vec;
use alloc::vec::Vec;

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

    /// Returns whether the graph has exactly one valid topological ordering.
    ///
    /// A unique order means every execution frontier contains exactly one ready
    /// node, so a scheduler cannot extract parallel work from this graph.
    pub fn has_unique_topological_order(&self) -> Result<bool, DependencyGraphError> {
        let mut remaining = self.initial_in_degrees();
        let mut ready: BTreeSet<usize> = remaining
            .iter()
            .enumerate()
            .filter_map(|(index, count)| (*count == 0).then_some(index))
            .collect();
        let mut completed = 0;
        let mut unique = true;

        while let Some(index) = ready.iter().next().copied() {
            unique &= ready.len() == 1;
            ready.remove(&index);
            completed += 1;

            for &dependent in self.dependents(index) {
                remaining[dependent] -= 1;
                if remaining[dependent] == 0 {
                    ready.insert(dependent);
                }
            }
        }

        if completed == self.len() {
            return Ok(unique);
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
#[path = "tests/dependency_graph/mod.rs"]
mod tests;
