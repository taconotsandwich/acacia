use crate::graph_authoring::{GraphEditorSnapshot, GraphNodeCreateOption, GraphTemplateOption};
use acacia_editor::state::EditorPanelSnapshot;
use std::sync::OnceLock;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphPanelSnapshot {
    pub graph_editor: Option<GraphEditorSnapshot>,
    pub graph_node_create_options: Vec<GraphNodeCreateOption>,
    pub graph_templates: Vec<GraphTemplateOption>,
    pub live_inspection_active: bool,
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
