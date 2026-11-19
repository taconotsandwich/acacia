use super::GraphSurfaceState;
use crate::graph_projection::list_element;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor::state::ComponentArrayOp;

/// Commit a field's text to the node or edge that owns it.
pub fn commit_property(
    session: &mut EditorSession,
    owner: &str,
    property: &str,
    component: i32,
    text: &str,
) -> EditorCommandResult {
    let edge = session.graph_has_edge(owner);
    let component = (component >= 0).then_some(component as usize);
    let committed = match (list_element(property), component) {
        (Some((list, index)), component) if edge => {
            session.set_graph_edge_list_element_by_text(owner, list, index, component, text)
        }
        (Some((list, index)), component) => {
            session.set_graph_node_list_element_by_text(owner, list, index, component, text)
        }
        (None, None) if edge => session.set_graph_edge_property_by_text(owner, property, text),
        (None, None) => session.set_graph_node_property_by_text(owner, property, text),
        (None, Some(component)) if edge => {
            session.set_graph_edge_property_component_by_text(owner, property, component, text)
        }
        (None, Some(component)) => {
            session.set_graph_node_property_component_by_text(owner, property, component, text)
        }
    };
    committed.0
}

/// Insert, remove or move an element of the list the node or edge `owner` holds.
pub fn edit_list(
    session: &mut EditorSession,
    owner: &str,
    property: &str,
    operation: ComponentArrayOp,
) -> EditorCommandResult {
    let edited = if session.graph_has_edge(owner) {
        session.edit_graph_edge_list(owner, property, operation)
    } else {
        session.edit_graph_node_list(owner, property, operation)
    };
    edited.0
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
