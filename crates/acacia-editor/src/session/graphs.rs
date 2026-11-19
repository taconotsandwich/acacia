use std::collections::{BTreeMap, BTreeSet};

use acacia_api_desc::DescriptorKey;
use acacia_graph::{
    CoalesceKey, EdgeId, GraphCommand, GraphEdge, GraphElementId, GraphEndpoint, GraphNode,
    GraphTransaction, GraphTransactionError, GraphValue, NodeId, PortCapacity, PortDirection,
    PortId, descriptor,
};

use super::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession, PreviewSubject,
    project,
};
use crate::EditorHistoryReplay;
use crate::graph_authoring::{
    GraphAuthoringError, GraphEditOutcome, GraphEditorSession, GraphEditorSnapshot,
    GraphEnumOption, GraphImportState, GraphNodeCreateOption,
};
use crate::state::AssetLifecycleState;

#[path = "graphs/connections.rs"]
mod connections;
#[path = "graphs/document.rs"]
mod document;
#[path = "graphs/edges.rs"]
mod edges;
#[path = "graphs/editing.rs"]
mod editing;
#[path = "graphs/lifecycle.rs"]
mod lifecycle;
#[path = "graphs/lists.rs"]
mod lists;
#[path = "graphs/nodes.rs"]
mod nodes;
#[path = "graphs/references.rs"]
mod references;
#[path = "graphs/regions.rs"]
mod regions;
#[path = "graphs/schemas.rs"]
mod schemas;
#[path = "graphs/view.rs"]
mod view;

const GRAPH_REFRESH_HINTS: &[EditorRefreshHint] = &[
    EditorRefreshHint::Assets,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

pub use schemas::{GraphChoiceRequest, GraphConnectionProposal, GraphSchemaHooks};

#[derive(Debug, Default)]
pub(super) struct GraphDomain {
    session: Option<GraphEditorSession>,
    clipboard: Option<acacia_graph::GraphFragment>,
    schemas: schemas::GraphSchemas,
}

// Only the 3D animation session reads the open Graph's document.
#[cfg(feature = "editor-package-acacia-animation3d")]
impl EditorSession {
    /// The document of `asset` as it stands, when that is the Graph open now.
    pub(super) fn open_graph_document(
        &self,
        asset: acacia_core::AssetId,
    ) -> Option<&acacia_graph::GraphDocument> {
        let open = self.graph.session.as_ref();
        open.filter(|session| session.asset_id() == asset)
            .map(|session| session.source().graph())
    }
}

#[cfg(test)]
#[path = "../tests/session/graphs/mod.rs"]
mod tests;
