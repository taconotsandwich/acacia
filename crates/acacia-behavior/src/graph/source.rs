use super::{RegionId, StateId};

/// The authored document a compiled graph came from and its elements, as raw UUID values. A graph
/// built in code has none. `revision` identifies what was compiled, so moving a node in the editor
/// does not change it, and editing what the graph does does.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GraphSource {
    pub(crate) graph: u128,
    pub(crate) revision: u64,
    pub(crate) regions: Vec<RegionSource>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RegionSource {
    pub(crate) region: u128,
    pub(crate) members: Vec<u128>,
}

impl GraphSource {
    pub fn graph(&self) -> u128 {
        self.graph
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn region(&self, region: RegionId) -> u128 {
        self.regions[region.index()].region
    }

    pub fn state(&self, region: RegionId, state: StateId) -> u128 {
        self.regions[region.index()].members[state.index()]
    }

    /// `node` is a tree node's position in preorder.
    pub fn node(&self, region: RegionId, node: usize) -> u128 {
        self.regions[region.index()].members[node]
    }
}
