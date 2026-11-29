use super::GraphSurfaceState;
use crate::graph_projection::{VARIABLE_NAME, list_element};
use crate::session::GraphEditing;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor::state::ComponentArrayOp;

/// Commit a field's text to the node, edge, variable or graph that owns it.
pub fn commit_property(
    session: &mut EditorSession,
    owner: &str,
    property: &str,
    component: i32,
    text: &str,
) -> EditorCommandResult {
    let component = (component >= 0).then_some(component as usize);
    if session.graphs().graph_is_document(owner) {
        return session
            .graphs_mut()
            .set_graph_setting_by_text(property, component, text)
            .0;
    }
    if session.graphs().graph_has_variable(owner) {
        let committed = if property == VARIABLE_NAME {
            session.graphs_mut().rename_graph_variable(owner, text)
        } else {
            session
                .graphs_mut()
                .set_graph_variable_default_by_text(owner, component, text)
        };
        return committed.0;
    }
    let edge = session.graphs().graph_has_edge(owner);
    let committed = match (list_element(property), component) {
        (Some((list, index, fields)), component) if edge => session
            .graphs_mut()
            .set_graph_edge_list_element_by_text(owner, list, index, &fields, component, text),
        (Some((list, index, fields)), component) => session
            .graphs_mut()
            .set_graph_node_list_element_by_text(owner, list, index, &fields, component, text),
        (None, None) if edge => session
            .graphs_mut()
            .set_graph_edge_property_by_text(owner, property, text),
        (None, None) => session
            .graphs_mut()
            .set_graph_node_property_by_text(owner, property, text),
        (None, Some(component)) if edge => session
            .graphs_mut()
            .set_graph_edge_property_component_by_text(owner, property, component, text),
        (None, Some(component)) => session
            .graphs_mut()
            .set_graph_node_property_component_by_text(owner, property, component, text),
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
    let edited = if session.graphs().graph_has_edge(owner) {
        session
            .graphs_mut()
            .edit_graph_edge_list(owner, property, operation)
    } else {
        session
            .graphs_mut()
            .edit_graph_node_list(owner, property, operation)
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
        let offset = session
            .graphs()
            .graph_clipboard_bounds()
            .map_or([0.0; 2], |bounds| {
                [
                    surface_point[0] - origin[0] - bounds[0],
                    surface_point[1] - origin[1] - bounds[1],
                ]
            });
        session.graphs_mut().paste_graph_clipboard(offset).0
    }
    pub fn duplicate(&self, session: &mut EditorSession) -> EditorCommandResult {
        session
            .graphs_mut()
            .duplicate_graph_selection([40.0, 40.0])
            .0
    }
    pub fn frame_selection(
        &self,
        session: &mut EditorSession,
        viewport: [f32; 2],
    ) -> EditorCommandResult {
        session
            .graphs_mut()
            .frame_graph_selection_in_viewport(viewport, self.origin())
    }
    pub fn origin(&self) -> [f32; 2] {
        self.last_origin
            .get()
            .map_or([0.0; 2], |(_, origin)| origin)
    }
}
