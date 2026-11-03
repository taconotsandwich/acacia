use super::GraphSurfaceState;
use crate::graph_projection::list_element;
use acacia_editor::session::{EditorCommandResult, EditorSession};

pub fn commit_property(
    session: &mut EditorSession,
    node: &str,
    property: &str,
    component: i32,
    text: &str,
) -> EditorCommandResult {
    if let Some((list, index)) = list_element(property) {
        let component = (component >= 0).then_some(component as usize);
        return session
            .set_graph_node_list_element_by_text(node, list, index, component, text)
            .0;
    }
    if component < 0 {
        session
            .set_graph_node_property_by_text(node, property, text)
            .0
    } else {
        session
            .set_graph_node_property_component_by_text(node, property, component as usize, text)
            .0
    }
}

impl GraphSurfaceState {
    pub fn paste_at(
        &self,
        session: &mut EditorSession,
        surface_point: [f32; 2],
    ) -> EditorCommandResult {
        let origin = self.origin();
        let offset = session.graph_clipboard_bounds().map_or([0.0; 2], |bounds| {
            [
                surface_point[0] - origin[0] - bounds[0],
                surface_point[1] - origin[1] - bounds[1],
            ]
        });
        session.paste_graph_clipboard(offset).0
    }
    pub fn duplicate(&self, session: &mut EditorSession) -> EditorCommandResult {
        session.duplicate_graph_selection([40.0, 40.0]).0
    }
    pub fn frame_selection(
        &self,
        session: &mut EditorSession,
        viewport: [f32; 2],
    ) -> EditorCommandResult {
        session.frame_graph_selection_in_viewport(viewport, self.origin())
    }
    pub fn origin(&self) -> [f32; 2] {
        self.last_origin
            .get()
            .map_or([0.0; 2], |(_, origin)| origin)
    }
}
