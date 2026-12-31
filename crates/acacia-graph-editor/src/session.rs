use crate::graph_authoring::{
    GraphAuthoringError, GraphContextActionExecution, GraphEditOutcome, GraphEditorSession, GraphEditorSnapshot,
    GraphEnumOption, GraphImportState, GraphNodeCreateOption, GraphSessionSummary,
};
use crate::live::GraphLiveAdapterRegistry;
use crate::preview::GraphNodePreviewRegistry;
use crate::project;
use acacia_api_desc::DescriptorKey;
use acacia_core::{PortCapacity, PortDirection};
use acacia_editor::EditorHistoryReplay;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession, PreviewSubject, SessionDomain,
};
use acacia_editor::state::AssetLifecycleState;
use acacia_graph::{
    CoalesceKey, EdgeId, GraphCommand, GraphEdge, GraphElementId, GraphEndpoint, GraphNode, GraphSessionId,
    GraphTransaction, GraphTransactionError, GraphValue, NodeId, PortId, descriptor,
};
use schemas::GraphConnectionProposal;
use std::borrow::{Borrow, BorrowMut};
use std::collections::{BTreeMap, BTreeSet};

mod actions;
mod connections;
mod document;
mod edges;
mod editing;
mod lifecycle;
mod lists;
mod live;
mod materials;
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

type PanelPreviewStamp = (acacia_core::AssetId, u64, u64);

#[derive(Debug, Default)]
struct GraphDomain {
    sessions: BTreeMap<GraphSessionId, GraphEditorSession>,
    active: Option<GraphSessionId>,
    embedded_windows: BTreeMap<String, GraphSessionId>,
    clipboard: Option<acacia_graph::GraphFragment>,
    schemas: schemas::GraphSchemas,
    debug_targets: BTreeMap<GraphSessionId, uuid::Uuid>,
    last_live_sessions: BTreeMap<GraphSessionId, acacia_inspection::PlaySessionId>,
    live_adapters: GraphLiveAdapterRegistry,
    previews: GraphNodePreviewRegistry,
    failed_previews: BTreeMap<(GraphSessionId, NodeId), String>,
    panel_preview_stamps: BTreeMap<GraphSessionId, PanelPreviewStamp>,
}

impl GraphDomain {
    fn active_session(&self) -> Option<&GraphEditorSession> {
        self.active.and_then(|id| self.sessions.get(&id))
    }

    fn active_session_mut(&mut self) -> Option<&mut GraphEditorSession> {
        let id = self.active?;
        self.sessions.get_mut(&id)
    }

    fn session(&self, id: GraphSessionId) -> Option<&GraphEditorSession> {
        self.sessions.get(&id)
    }

    fn session_mut(&mut self, id: GraphSessionId) -> Option<&mut GraphEditorSession> {
        self.sessions.get_mut(&id)
    }
}

impl SessionDomain for GraphDomain {
    fn project(&self, session: &EditorSession, snapshot: &mut acacia_editor::state::EditorPanelSnapshot) {
        let graphs = session.graphs();
        let graph_sessions = self
            .sessions
            .keys()
            .copied()
            .filter_map(|id| {
                let snap = graphs.snapshot_for_session(id)?;
                let options = graphs.node_create_options_for_session(id);
                Some((id, (snap, options)))
            })
            .collect();
        let graph_editor = graphs.graph_snapshot();
        let live_adapter_available = graph_editor
            .as_ref()
            .is_some_and(|graph| graphs.has_live_adapter(graph.document.domain.key.as_str()));
        snapshot.extensions.insert(crate::snapshot::GraphPanelSnapshot {
            active_session_id: graphs.active_session_id(),
            graph_editor,
            graph_node_create_options: graphs.graph_node_create_options(),
            graph_sessions,
            embedded_windows: self.embedded_windows.clone(),
            graph_templates: graphs.graph_templates(),
            live_inspection_active: session.shown_inspection_session().is_some(),
            live_adapter_available,
            preview_generation: self.previews.generation(),
            failed_previews: self.failed_previews.clone(),
        });
    }

    fn reset_project(&mut self) -> bool {
        self.sessions.clear();
        self.active = None;
        self.embedded_windows.clear();
        self.clipboard = None;
        self.debug_targets.clear();
        self.last_live_sessions.clear();
        self.live_adapters.clear();
        self.previews.clear();
        self.failed_previews.clear();
        self.panel_preview_stamps.clear();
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

    pub(crate) fn resolve_session_id(
        &self,
        session: Option<GraphSessionId>,
    ) -> Result<GraphSessionId, GraphAuthoringError> {
        match session {
            Some(id) if self.graph().sessions.contains_key(&id) => Ok(id),
            Some(id) => Err(GraphAuthoringError::UnknownSession(id)),
            None => self.graph().active.ok_or(GraphAuthoringError::NoOpenGraph),
        }
    }

    pub fn open_graph_document(&self, asset: acacia_core::AssetId) -> Option<&acacia_graph::GraphDocument> {
        if let Some(session) = self
            .graph()
            .active_session()
            .filter(|session| session.asset_id() == asset)
        {
            return Some(session.source().graph());
        }
        self.graph()
            .sessions
            .values()
            .find(|session| session.asset_id() == asset)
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
