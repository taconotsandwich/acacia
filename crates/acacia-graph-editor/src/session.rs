use crate::graph_authoring::{
    GraphAuthoringError, GraphEditOutcome, GraphEditorSession, GraphEditorSnapshot, GraphEnumOption, GraphImportState,
    GraphNodeCreateOption,
};
use crate::project;
use acacia_api_desc::DescriptorKey;
use acacia_core::{PortCapacity, PortDirection};
use acacia_editor::EditorHistoryReplay;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession, PreviewSubject, SessionDomain,
};
use acacia_editor::state::AssetLifecycleState;
use acacia_graph::{
    CoalesceKey, EdgeId, GraphCommand, GraphEdge, GraphElementId, GraphEndpoint, GraphNode, GraphTransaction,
    GraphTransactionError, GraphValue, NodeId, PortId, descriptor,
};
use schemas::GraphConnectionProposal;
use std::borrow::{Borrow, BorrowMut};
use std::collections::{BTreeMap, BTreeSet};
mod connections;
mod document;
mod edges;
mod editing;
mod lifecycle;
mod lists;
mod live;
mod nodes;
mod references;
mod regions;
pub(crate) mod registration;
pub mod schemas;
mod view;

const GRAPH_REFRESH_HINTS: &[EditorRefreshHint] = &[
    EditorRefreshHint::Assets,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

#[derive(Debug, Default)]
struct GraphDomain {
    session: Option<GraphEditorSession>,
    clipboard: Option<acacia_graph::GraphFragment>,
    schemas: schemas::GraphSchemas,
    debug_target: Option<uuid::Uuid>,
    last_live_session: Option<acacia_inspection::PlaySessionId>,
}

impl SessionDomain for GraphDomain {
    fn project(&self, session: &EditorSession, snapshot: &mut acacia_editor::state::EditorPanelSnapshot) {
        let graphs = session.graphs();
        snapshot.extensions.insert(crate::snapshot::GraphPanelSnapshot {
            graph_editor: graphs.graph_snapshot(),
            graph_node_create_options: graphs.graph_node_create_options(),
            graph_templates: graphs.graph_templates(),
            live_inspection_active: graphs.live_inspection_active(),
        });
    }

    fn reset_project(&mut self) -> bool {
        self.session = None;
        self.clipboard = None;
        self.debug_target = None;
        self.last_live_session = None;
        true
    }
}

pub struct GraphSession<S> {
    editor: S,
    empty: GraphDomain,
}

pub trait GraphEditing {
    fn graphs(&self) -> GraphSession<&EditorSession>;
    fn graphs_mut(&mut self) -> GraphSession<&mut EditorSession>;
}

impl GraphEditing for EditorSession {
    fn graphs(&self) -> GraphSession<&EditorSession> {
        GraphSession {
            editor: self,
            empty: GraphDomain::default(),
        }
    }
    fn graphs_mut(&mut self) -> GraphSession<&mut EditorSession> {
        GraphSession {
            editor: self,
            empty: GraphDomain::default(),
        }
    }
}

impl<S: Borrow<EditorSession>> GraphSession<S> {
    fn editor(&self) -> &EditorSession {
        self.editor.borrow()
    }
    fn graph(&self) -> &GraphDomain {
        self.editor().domain::<GraphDomain>().unwrap_or(&self.empty)
    }
    pub fn open_graph_document(&self, asset: acacia_core::AssetId) -> Option<&acacia_graph::GraphDocument> {
        self.graph()
            .session
            .as_ref()
            .filter(|session| session.asset_id() == asset)
            .map(|session| session.source().graph())
    }
}
impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    fn editor_mut(&mut self) -> &mut EditorSession {
        self.editor.borrow_mut()
    }
    fn graph_mut(&mut self) -> &mut GraphDomain {
        self.editor_mut().domain_mut::<GraphDomain>()
    }
}

#[cfg(test)]
#[path = "tests/session/mod.rs"]
mod tests;
