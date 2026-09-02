//! Where a compiled node came from.

use serde::{Deserialize, Serialize};

use crate::compiled::node::CompiledNodeId;
use crate::compiled::strings::CompiledStringId;

/// The authored origin of every node in a compiled document.
///
/// Diagnostics, the editor's inspector, and source-preserving rewrites all
/// need to name the line an element was authored on. The table is parallel to
/// the node table, so a node's provenance is a direct index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledSource {
    /// The authored document's path, as the compiler was given it.
    pub document: CompiledStringId,
    /// The authored line of each node, indexed by node.
    pub lines: Vec<u32>,
}

impl CompiledSource {
    /// The authored line `node` came from, or `None` when the node is not part
    /// of this document.
    pub fn line(&self, node: CompiledNodeId) -> Option<u32> {
        self.lines.get(node.index() as usize).copied()
    }
}
