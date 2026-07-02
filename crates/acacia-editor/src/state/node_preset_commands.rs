use acacia_node::Transform2DData;
use uuid::Uuid;

use super::command_state::{EditorCommand, SelectionState};
use super::component_tables::component_default_table;
use super::console::ConsoleEntry;
use super::node_placement::DimensionEdgeFraming;
use super::node_validation::{validate_node_name, validate_node_transform};
use super::{dimension_label, EditorState, EditorStateError, Node, NodeDimension};

impl EditorState {
    /// Create a node pre-fitted with `components` as ONE undoable action.
    ///
    /// `base_name` is auto-uniquified the same way bare creation uniquifies
    /// "Node" (e.g. "Camera", "Camera 2", ...). Every component is resolved
    /// against the descriptor manifest up front and seeded with its descriptor
    /// defaults (the same `component_default_table` path `attach_component_to_node`
    /// uses, so harvested `default_fn` values flow through). An unknown component
    /// name is a hard error that creates nothing and pushes no command, guarding
    /// against manifest drift in a preset table. The new node is selected, exactly
    /// like bare creation.
    pub fn create_node_with_preset(
        &mut self,
        base_name: &str,
        components: &[&str],
        dimension: NodeDimension,
    ) -> Result<String, EditorStateError> {
        if self.world_document.is_none() {
            self.console_entries.push(ConsoleEntry::warn(
                "Open a world before creating nodes.",
                "world nodes",
            ));
            return Err(EditorStateError::NoWorldDocument);
        }

        let descriptors = components
            .iter()
            .map(|component| {
                self.find_component_descriptor(component)
                    .cloned()
                    .ok_or_else(|| EditorStateError::UnknownComponent((*component).to_string()))
            })
            .collect::<Result<Vec<_>, _>>()?;

        let mut parent_id = match self.parent_for_new_node() {
            Ok(parent_id) => parent_id,
            Err(err) => {
                self.console_entries
                    .push(ConsoleEntry::warn(err.to_string(), "world nodes"));
                return Err(err);
            }
        };
        if let Some(selected_parent) = parent_id.clone() {
            if self
                .check_dimension_edge(
                    DimensionEdgeFraming::Create,
                    dimension,
                    Some(&selected_parent),
                )
                .is_err()
            {
                let parent_dim = self.node_dimension_for_id(&selected_parent);
                self.console_entries.push(ConsoleEntry::info(
                    format!(
                        "Created {} {base_name} at top level: the selected {} node cannot parent it.",
                        dimension_label(dimension),
                        dimension_label(parent_dim)
                    ),
                    "world nodes",
                ));
                parent_id = None;
            }
        }
        let order = self.next_sibling_order(parent_id.as_deref());
        let node_id = Uuid::new_v4().to_string();
        let node_name = self.next_node_name(base_name);
        validate_node_name(&node_id, &node_name)?;

        let mut node = Node::new_with_dimension(node_id.clone(), node_name.clone(), dimension)
            .with_parent_id(parent_id)
            .with_order(order)
            .with_transform([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0]);
        if dimension == NodeDimension::D2 {
            node = node.with_transform_2d(Transform2DData::default());
        }
        validate_node_transform(&node)?;
        for descriptor in &descriptors {
            node.components.insert(
                descriptor.name.clone(),
                toml::Value::Table(component_default_table(descriptor)),
            );
        }
        node.refresh_inspector_fields();

        let mut after_nodes = self.nodes.clone();
        after_nodes.push(node);

        let mut after = self.current_world_state();
        after.nodes = after_nodes;
        after.selection = SelectionState::node(node_id);
        after.viewport_status = format!("Created node: {node_name}");

        self.execute_command(EditorCommand::World {
            label: format!("Create {node_name}"),
            before: self.current_world_state(),
            after,
        });
        Ok(self.selected_node_id.clone())
    }
}
