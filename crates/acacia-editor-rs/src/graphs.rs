//! Editor Graph session API backed by the host's multi-session routes.

use std::fmt;

use acacia_core::AssetId;
use acacia_graph::{
    EdgeId, GraphContextAction, GraphContextTarget, GraphDiagnostic, GraphDocument, GraphElementId, GraphId,
    GraphLiveState, GraphNodePreviewAnswer, GraphSessionId, NodeId, NodeKindDescriptor, PortId, VariableId,
};
use serde_json::{Value, json};

use crate::{EditorContext, EditorContextError};

mod codec;

const ROUTE_OPEN: &str = "Acacia.Editor.Authoring.Graph.Open";
const ROUTE_OPEN_NEW: &str = "Acacia.Editor.Authoring.Graph.OpenNew";
const ROUTE_CREATE_FROM_TEMPLATE: &str = "Acacia.Editor.Authoring.Graph.CreateFromTemplate";
const ROUTE_LIST_SESSIONS: &str = "Acacia.Editor.Authoring.Graph.ListSessions";
const ROUTE_SET_ACTIVE_SESSION: &str = "Acacia.Editor.Authoring.Graph.SetActiveSession";
const ROUTE_EMBED_IN_WINDOW: &str = "Acacia.Editor.Authoring.Graph.EmbedInWindow";
const ROUTE_RELOAD: &str = "Acacia.Editor.Authoring.Graph.Reload";
const ROUTE_CLOSE: &str = "Acacia.Editor.Authoring.Graph.Close";
const ROUTE_SNAPSHOT: &str = "Acacia.Editor.Authoring.Graph.Snapshot";
const ROUTE_SELECT: &str = "Acacia.Editor.Authoring.Graph.Select";
const ROUTE_CREATE_NODE: &str = "Acacia.Editor.Authoring.Graph.CreateNode";
const ROUTE_MOVE_NODE: &str = "Acacia.Editor.Authoring.Graph.MoveNode";
const ROUTE_DELETE_SELECTION: &str = "Acacia.Editor.Authoring.Graph.DeleteSelection";
const ROUTE_CONNECT_PORTS: &str = "Acacia.Editor.Authoring.Graph.ConnectPorts";
const ROUTE_DISCONNECT_EDGE: &str = "Acacia.Editor.Authoring.Graph.DisconnectEdge";
const ROUTE_SET_NODE_PROPERTY: &str = "Acacia.Editor.Authoring.Graph.SetNodeProperty";
const ROUTE_SET_VIEWPORT: &str = "Acacia.Editor.Authoring.Graph.SetViewport";
const ROUTE_FRAME_SELECTION: &str = "Acacia.Editor.Authoring.Graph.FrameSelection";
const ROUTE_REVEAL_NODE: &str = "Acacia.Editor.Authoring.Graph.RevealNode";
const ROUTE_ADD_VARIABLE: &str = "Acacia.Editor.Authoring.Graph.AddVariable";
const ROUTE_RENAME_VARIABLE: &str = "Acacia.Editor.Authoring.Graph.RenameVariable";
const ROUTE_SET_VARIABLE_DEFAULT: &str = "Acacia.Editor.Authoring.Graph.SetVariableDefault";
const ROUTE_REMOVE_VARIABLE: &str = "Acacia.Editor.Authoring.Graph.RemoveVariable";
const ROUTE_LIVE_STATE: &str = "Acacia.Editor.Authoring.Graph.LiveState";
const ROUTE_SET_DEBUG_TARGET: &str = "Acacia.Editor.Authoring.Graph.SetDebugTarget";
const ROUTE_CONTEXT_ACTIONS: &str = "Acacia.Editor.Authoring.Graph.ContextActions";
const ROUTE_EXECUTE_CONTEXT_ACTION: &str = "Acacia.Editor.Authoring.Graph.ExecuteContextAction";
const ROUTE_SEARCH_ENTRIES: &str = "Acacia.Editor.Authoring.Graph.SearchEntries";
const ROUTE_NODE_PREVIEWS: &str = "Acacia.Editor.Authoring.Graph.NodePreviews";

/// Why a [`GraphEditor`] or [`GraphSessionHandle`] operation failed.
#[derive(Debug)]
pub enum GraphEditorError {
    EditorContext(EditorContextError),
    MissingField { field: &'static str },
    UnexpectedValue { field: &'static str },
    DecodeResponse(Box<dyn std::error::Error + Send + Sync>),
    EncodeRequest(Box<dyn std::error::Error + Send + Sync>),
    InvalidSessionId(String),
    InvalidAssetId(String),
    InvalidElementId(String),
}

impl fmt::Display for GraphEditorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorContext(error) => fmt::Display::fmt(error, f),
            Self::MissingField { field } => write!(f, "Graph route response is missing field '{field}'"),
            Self::UnexpectedValue { field } => write!(f, "Graph route response has an unexpected value for '{field}'"),
            Self::DecodeResponse(error) => fmt::Display::fmt(error, f),
            Self::EncodeRequest(error) => fmt::Display::fmt(error, f),
            Self::InvalidSessionId(value) => write!(f, "Invalid graph session id '{value}'"),
            Self::InvalidAssetId(value) => write!(f, "Invalid graph asset id '{value}'"),
            Self::InvalidElementId(value) => write!(f, "Invalid graph element id '{value}'"),
        }
    }
}

impl std::error::Error for GraphEditorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorContext(error) => Some(error),
            Self::DecodeResponse(error) | Self::EncodeRequest(error) => Some(error.as_ref()),
            Self::MissingField { .. }
            | Self::UnexpectedValue { .. }
            | Self::InvalidSessionId(_)
            | Self::InvalidAssetId(_)
            | Self::InvalidElementId(_) => None,
        }
    }
}

impl From<EditorContextError> for GraphEditorError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

/// Transient viewport pan, zoom, and selection state for one graph session.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphViewState {
    pub pan: [f32; 2],
    pub zoom: f32,
    pub selection: Vec<GraphElementId>,
    pub primary: Option<GraphElementId>,
}

/// Runtime import status of an authored graph source after its last commit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GraphImportState {
    NotAttempted,
    Imported,
    Failed(String),
}

/// One node creation palette entry offered by a graph session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GraphNodeCreateOption {
    pub kind: String,
    pub label: String,
    pub category: String,
}

/// Immutable snapshot of one open graph authoring session.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphEditorSnapshot {
    pub session_id: Option<GraphSessionId>,
    pub asset_id: AssetId,
    pub source_path: String,
    pub source_hash: String,
    pub revision: u64,
    pub document: GraphDocument,
    pub view: GraphViewState,
    pub diagnostics: Vec<GraphDiagnostic>,
    pub import_state: GraphImportState,
    pub node_create_options: Vec<GraphNodeCreateOption>,
}

/// Result metadata for one committed graph editing transaction.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphEditOutcome {
    pub transaction_id: String,
    pub revision: u64,
    pub created: Vec<GraphElementId>,
    pub affected: Vec<GraphElementId>,
    pub import_state: GraphImportState,
}

/// Summary of one open graph session returned by [`GraphEditor::open_sessions`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GraphSessionSummary {
    pub session_id: GraphSessionId,
    pub asset_id: AssetId,
    pub source_path: String,
    pub domain: String,
    pub revision: u64,
    pub active: bool,
}

/// Result of executing a domain context menu action in an open graph session.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphContextActionExecution {
    pub edit: Option<GraphEditOutcome>,
    pub open_asset: Option<AssetId>,
    pub reveal_node: Option<(GraphId, NodeId)>,
    pub message: Option<String>,
}

/// Entry point for opening, listing, activating, and embedding graph sessions.
pub struct GraphEditor;

impl GraphEditor {
    /// Open an authored graph asset in the active editor graph session.
    pub fn open(asset_id: AssetId) -> Result<GraphSessionHandle, GraphEditorError> {
        let reply = invoke(ROUTE_OPEN, json!({ "asset": asset_id.to_string() }))?;
        let snapshot = codec::decode_snapshot(&reply)?;
        let session_id = snapshot
            .session_id
            .ok_or(GraphEditorError::MissingField { field: "sessionId" })?;
        Ok(GraphSessionHandle::new(session_id, snapshot.asset_id))
    }

    /// Open an authored graph asset in a new concurrent editor graph session.
    pub fn open_new(asset_id: AssetId) -> Result<GraphSessionHandle, GraphEditorError> {
        let reply = invoke(ROUTE_OPEN_NEW, json!({ "asset": asset_id.to_string() }))?;
        let snapshot = codec::decode_snapshot(&reply)?;
        let session_id = snapshot
            .session_id
            .ok_or(GraphEditorError::MissingField { field: "sessionId" })?;
        Ok(GraphSessionHandle::new(session_id, snapshot.asset_id))
    }

    /// Create a new authored graph asset from a declared domain template and
    /// return a handle to its opened session.
    pub fn create_from_template(template: &str, name: &str) -> Result<GraphSessionHandle, GraphEditorError> {
        let reply = invoke(
            ROUTE_CREATE_FROM_TEMPLATE,
            json!({ "template": template, "name": name }),
        )?;
        let session_id = codec::parse_session_id(&reply, "sessionId")?;
        let asset_id = codec::parse_asset_id(&reply, "assetId")?;
        Ok(GraphSessionHandle::new(session_id, asset_id))
    }

    /// List summaries of all currently open editor graph sessions.
    pub fn open_sessions() -> Result<Vec<GraphSessionSummary>, GraphEditorError> {
        let reply = invoke(ROUTE_LIST_SESSIONS, json!({}))?;
        codec::decode_session_summaries(&reply)
    }

    /// Return a handle to the currently active graph session, if any is open.
    pub fn active_session() -> Result<Option<GraphSessionHandle>, GraphEditorError> {
        let reply = invoke(ROUTE_LIST_SESSIONS, json!({}))?;
        let active_id = match reply.get("activeSessionId") {
            None | Some(Value::Null) => return Ok(None),
            Some(Value::String(raw)) => raw
                .parse::<GraphSessionId>()
                .map_err(|_| GraphEditorError::InvalidSessionId(raw.clone()))?,
            Some(_) => {
                return Err(GraphEditorError::UnexpectedValue {
                    field: "activeSessionId",
                });
            }
        };
        let summaries = codec::decode_session_summaries(&reply)?;
        let Some(summary) = summaries.into_iter().find(|entry| entry.session_id == active_id) else {
            return Ok(None);
        };
        Ok(Some(GraphSessionHandle::new(summary.session_id, summary.asset_id)))
    }

    /// Switch the active editor graph session to an already-open session.
    pub fn set_active_session(session: GraphSessionId) -> Result<GraphEditorSnapshot, GraphEditorError> {
        let reply = invoke(ROUTE_SET_ACTIVE_SESSION, json!({ "session": session.to_string() }))?;
        codec::decode_snapshot(&reply)
    }

    /// Bind an open graph session to a custom editor window and make it active.
    pub fn embed_in_window(session: GraphSessionId, window_id: &str) -> Result<GraphEditorSnapshot, GraphEditorError> {
        let reply = invoke(
            ROUTE_EMBED_IN_WINDOW,
            json!({ "session": session.to_string(), "window": window_id }),
        )?;
        codec::decode_snapshot(&reply)
    }
}

/// Handle addressing one open editor graph session across routes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphSessionHandle {
    id: GraphSessionId,
    asset_id: AssetId,
}

impl GraphSessionHandle {
    pub const fn new(id: GraphSessionId, asset_id: AssetId) -> Self {
        Self { id, asset_id }
    }

    pub const fn id(&self) -> GraphSessionId {
        self.id
    }

    pub const fn asset_id(&self) -> AssetId {
        self.asset_id
    }

    pub fn reload(&self) -> Result<GraphEditorSnapshot, GraphEditorError> {
        let reply = invoke(ROUTE_RELOAD, json!({ "session": self.id.to_string() }))?;
        codec::decode_snapshot(&reply)
    }

    pub fn close(&self) -> Result<(), GraphEditorError> {
        invoke(ROUTE_CLOSE, json!({ "session": self.id.to_string() }))?;
        Ok(())
    }

    pub fn snapshot(&self) -> Result<GraphEditorSnapshot, GraphEditorError> {
        let reply = invoke(ROUTE_SNAPSHOT, json!({ "session": self.id.to_string() }))?;
        codec::decode_snapshot(&reply)
    }

    pub fn select(&self, element: Option<GraphElementId>, additive: bool) -> Result<GraphViewState, GraphEditorError> {
        let arguments = match element {
            Some(element) => {
                let (kind, id) = codec::element_kind_and_id(element);
                json!({
                    "kind": kind,
                    "id": id,
                    "additive": additive,
                    "session": self.id.to_string(),
                })
            }
            None => json!({
                "id": Value::Null,
                "additive": additive,
                "session": self.id.to_string(),
            }),
        };
        let reply = invoke(ROUTE_SELECT, arguments)?;
        codec::decode_view_state(&reply)
    }

    pub fn create_node(&self, kind: &str, position: [f32; 2]) -> Result<GraphEditOutcome, GraphEditorError> {
        let reply = invoke(
            ROUTE_CREATE_NODE,
            json!({
                "kind": kind,
                "position": [f64::from(position[0]), f64::from(position[1])],
                "session": self.id.to_string(),
            }),
        )?;
        codec::decode_edit_outcome(&reply)
    }

    pub fn move_node(&self, node: NodeId, position: [f32; 2]) -> Result<GraphEditOutcome, GraphEditorError> {
        let reply = invoke(
            ROUTE_MOVE_NODE,
            json!({
                "node": node.to_string(),
                "position": [f64::from(position[0]), f64::from(position[1])],
                "session": self.id.to_string(),
            }),
        )?;
        codec::decode_edit_outcome(&reply)
    }

    pub fn delete_selection(&self) -> Result<Option<GraphEditOutcome>, GraphEditorError> {
        let reply = invoke(ROUTE_DELETE_SELECTION, json!({ "session": self.id.to_string() }))?;
        if reply.is_null() {
            Ok(None)
        } else {
            codec::decode_edit_outcome(&reply).map(Some)
        }
    }

    pub fn connect_ports(&self, from: PortId, to: PortId) -> Result<GraphEditOutcome, GraphEditorError> {
        let reply = invoke(
            ROUTE_CONNECT_PORTS,
            json!({
                "from": from.to_string(),
                "to": to.to_string(),
                "session": self.id.to_string(),
            }),
        )?;
        codec::decode_edit_outcome(&reply)
    }

    pub fn disconnect_edge(&self, edge: EdgeId) -> Result<GraphEditOutcome, GraphEditorError> {
        let reply = invoke(
            ROUTE_DISCONNECT_EDGE,
            json!({
                "edge": edge.to_string(),
                "session": self.id.to_string(),
            }),
        )?;
        codec::decode_edit_outcome(&reply)
    }

    pub fn set_node_property(
        &self,
        node: NodeId,
        property: &str,
        value: &str,
    ) -> Result<GraphEditOutcome, GraphEditorError> {
        let reply = invoke(
            ROUTE_SET_NODE_PROPERTY,
            json!({
                "node": node.to_string(),
                "property": property,
                "value": value,
                "session": self.id.to_string(),
            }),
        )?;
        codec::decode_edit_outcome(&reply)
    }

    pub fn set_viewport(&self, pan: [f32; 2], zoom: f32) -> Result<GraphViewState, GraphEditorError> {
        let reply = invoke(
            ROUTE_SET_VIEWPORT,
            json!({
                "pan": [f64::from(pan[0]), f64::from(pan[1])],
                "zoom": f64::from(zoom),
                "session": self.id.to_string(),
            }),
        )?;
        codec::decode_view_state(&reply)
    }

    pub fn frame_selection(&self) -> Result<GraphViewState, GraphEditorError> {
        let reply = invoke(ROUTE_FRAME_SELECTION, json!({ "session": self.id.to_string() }))?;
        codec::decode_view_state(&reply)
    }

    pub fn reveal_node(&self, graph: GraphId, node: NodeId) -> Result<GraphEditorSnapshot, GraphEditorError> {
        let reply = invoke(
            ROUTE_REVEAL_NODE,
            json!({
                "graph": graph.to_string(),
                "node": node.to_string(),
            }),
        )?;
        codec::decode_snapshot(&reply)
    }

    pub fn add_variable(
        &self,
        data_type: &str,
        name: Option<&str>,
        default_value: Option<&str>,
    ) -> Result<GraphEditOutcome, GraphEditorError> {
        let reply = invoke(
            ROUTE_ADD_VARIABLE,
            json!({
                "dataType": data_type,
                "name": name,
                "defaultValue": default_value,
                "session": self.id.to_string(),
            }),
        )?;
        codec::decode_edit_outcome(&reply)
    }

    pub fn rename_variable(&self, variable: VariableId, name: &str) -> Result<GraphEditOutcome, GraphEditorError> {
        let reply = invoke(
            ROUTE_RENAME_VARIABLE,
            json!({
                "variable": variable.to_string(),
                "name": name,
                "session": self.id.to_string(),
            }),
        )?;
        codec::decode_edit_outcome(&reply)
    }

    pub fn set_variable_default(
        &self,
        variable: VariableId,
        value: Option<&str>,
        component: Option<usize>,
    ) -> Result<GraphEditOutcome, GraphEditorError> {
        let reply = invoke(
            ROUTE_SET_VARIABLE_DEFAULT,
            json!({
                "variable": variable.to_string(),
                "value": value,
                "component": component,
                "session": self.id.to_string(),
            }),
        )?;
        codec::decode_edit_outcome(&reply)
    }

    pub fn remove_variable(&self, variable: VariableId) -> Result<GraphEditOutcome, GraphEditorError> {
        let reply = invoke(
            ROUTE_REMOVE_VARIABLE,
            json!({
                "variable": variable.to_string(),
                "session": self.id.to_string(),
            }),
        )?;
        codec::decode_edit_outcome(&reply)
    }

    pub fn live_state(&self) -> Result<GraphLiveState, GraphEditorError> {
        let reply = invoke(ROUTE_LIVE_STATE, json!({ "session": self.id.to_string() }))?;
        serde_json::from_value(reply).map_err(|error| GraphEditorError::DecodeResponse(Box::new(error)))
    }

    pub fn set_debug_target(&self, entity: Option<&str>) -> Result<(), GraphEditorError> {
        invoke(
            ROUTE_SET_DEBUG_TARGET,
            json!({
                "entity": entity,
                "session": self.id.to_string(),
            }),
        )?;
        Ok(())
    }

    pub fn context_actions(&self, target: &GraphContextTarget) -> Result<Vec<GraphContextAction>, GraphEditorError> {
        let target = serde_json::to_value(target).map_err(|error| GraphEditorError::EncodeRequest(Box::new(error)))?;
        let reply = invoke(
            ROUTE_CONTEXT_ACTIONS,
            json!({
                "target": target,
                "session": self.id.to_string(),
            }),
        )?;
        serde_json::from_value(reply).map_err(|error| GraphEditorError::DecodeResponse(Box::new(error)))
    }

    pub fn execute_context_action(
        &self,
        action: &str,
        target: &GraphContextTarget,
    ) -> Result<GraphContextActionExecution, GraphEditorError> {
        let target = serde_json::to_value(target).map_err(|error| GraphEditorError::EncodeRequest(Box::new(error)))?;
        let reply = invoke(
            ROUTE_EXECUTE_CONTEXT_ACTION,
            json!({
                "action": action,
                "target": target,
                "session": self.id.to_string(),
            }),
        )?;
        codec::decode_action_execution(&reply)
    }

    pub fn search_entries(&self, query: &str) -> Result<Vec<NodeKindDescriptor>, GraphEditorError> {
        let reply = invoke(
            ROUTE_SEARCH_ENTRIES,
            json!({
                "query": query,
                "session": self.id.to_string(),
            }),
        )?;
        serde_json::from_value(reply).map_err(|error| GraphEditorError::DecodeResponse(Box::new(error)))
    }

    pub fn node_previews(&self, nodes: Option<&[NodeId]>) -> Result<Vec<GraphNodePreviewAnswer>, GraphEditorError> {
        let nodes = nodes.map(|list| list.iter().map(ToString::to_string).collect::<Vec<_>>());
        let reply = invoke(
            ROUTE_NODE_PREVIEWS,
            json!({
                "nodes": nodes,
                "session": self.id.to_string(),
            }),
        )?;
        serde_json::from_value(reply).map_err(|error| GraphEditorError::DecodeResponse(Box::new(error)))
    }
}

fn invoke(route: &str, arguments: Value) -> Result<Value, GraphEditorError> {
    Ok(EditorContext::current()?.invoke(route, arguments)?)
}
