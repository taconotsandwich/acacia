use crate::graph_authoring::{GraphEditorSnapshot, GraphNodeCreateOption, GraphTemplateOption};
use acacia_editor::state::EditorPanelSnapshot;
use acacia_graph::{GraphSessionId, NodeId};
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphPanelSnapshot {
    pub active_session_id: Option<GraphSessionId>,
    pub graph_editor: Option<GraphEditorSnapshot>,
    pub graph_node_create_options: Vec<GraphNodeCreateOption>,
    pub graph_sessions: BTreeMap<GraphSessionId, (GraphEditorSnapshot, Vec<GraphNodeCreateOption>)>,
    pub embedded_windows: BTreeMap<String, GraphSessionId>,
    pub graph_templates: Vec<GraphTemplateOption>,
    pub live_inspection_active: bool,
    pub live_adapter_available: bool,
    pub preview_generation: u64,
    pub failed_previews: BTreeMap<(GraphSessionId, NodeId), String>,
}
pub trait GraphSnapshot {
    fn graph_panel(&self) -> &GraphPanelSnapshot;
}
impl GraphSnapshot for EditorPanelSnapshot {
    fn graph_panel(&self) -> &GraphPanelSnapshot {
        static EMPTY: OnceLock<GraphPanelSnapshot> = OnceLock::new();
        self.extensions
            .get()
            .unwrap_or_else(|| EMPTY.get_or_init(GraphPanelSnapshot::default))
    }
}
