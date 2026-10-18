use super::command_state::{EditorCommand, SelectionState};
use super::component_tables::component_default_table;
use super::console::ConsoleEntry;
use super::field_path::default_value_for_type;
use super::field_values::invalid_component_input;
use super::requirements::with_requirements;
use super::{
    component_attaches_to, component_dimension_label, dimension_label, EditorState,
    EditorStateError, NodeDimension,
};

impl EditorState {
    pub fn attach_component_to_node(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> Result<(), EditorStateError> {
        let descriptor = self
            .find_component_descriptor(component)
            .cloned()
            .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
        let Some(index) = self.nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };
        // Enforce the dimension rule even when the picker filter is bypassed (a
        // direct session call, an automation, a stale UI): a `Requires2D`/
        // `Requires3D` component lands only on a matching node, and a general node
        // accepts only `Any` components.
        let node_dim = self.nodes[index].dimension();
        if !component_attaches_to(descriptor.dimension, node_dim) {
            let label_name = self.nodes[index].label_for_status();
            self.console_entries.push(ConsoleEntry::warn(
                format!(
                    "Cannot attach {} ({}) to {label_name}: a {} node accepts only {} components.",
                    descriptor.display_name,
                    component_dimension_label(descriptor.dimension),
                    dimension_label(node_dim),
                    if node_dim == NodeDimension::General {
                        "Any"
                    } else {
                        dimension_label(node_dim)
                    },
                ),
                "inspector",
            ));
            return Err(EditorStateError::ComponentDimensionMismatch {
                component: descriptor.name.clone(),
                component_dim: component_dimension_label(descriptor.dimension),
                node: label_name,
                node_dim: dimension_label(node_dim),
            });
        }
        if self.nodes[index].components.contains_key(&descriptor.name) {
            return Ok(());
        }

        let mut next_node = self.nodes[index].clone();
        next_node.components.insert(
            descriptor.name.clone(),
            acacia_binary::Value::Table(component_default_table(&descriptor)),
        );
        let added = self.add_missing_requirements(&mut next_node, &descriptor)?;
        self.sweep_unreachable_references(&mut next_node)
            .map_err(|message| invalid_component_input(&descriptor.name, "", "", message))?;
        next_node.refresh_inspector_fields();

        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!(
            "Attached {} to {label_name}{}.",
            descriptor.display_name,
            with_requirements(&added)
        );

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Attach {} to {label_name}", descriptor.display_name),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    pub fn remove_component_from_node(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> Result<(), EditorStateError> {
        let descriptor = self
            .find_component_descriptor(component)
            .cloned()
            .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
        self.refuse_removal_while_required(node_id, &descriptor.name)?;
        if self.try_remove_instance_component_with_reference_graph(node_id, &descriptor.name)? {
            return Ok(());
        }
        let Some(index) = self.nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };
        if !self.nodes[index].components.contains_key(&descriptor.name) {
            return Err(EditorStateError::ComponentNotAttached(descriptor.name));
        }

        let mut next_node = self.nodes[index].clone();
        next_node.components.remove(&descriptor.name);
        self.sweep_unreachable_references(&mut next_node)
            .map_err(|message| invalid_component_input(&descriptor.name, "", "", message))?;
        next_node.refresh_inspector_fields();

        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Removed {} from {label_name}.", descriptor.display_name);

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Remove {} from {label_name}", descriptor.display_name),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    pub fn reset_component_on_node(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> Result<(), EditorStateError> {
        let descriptor = self
            .find_component_descriptor(component)
            .cloned()
            .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
        let mut instance_reset = component_default_table(&descriptor);
        for field in &descriptor.fields {
            instance_reset
                .entry(field.name.clone())
                .or_insert_with(|| default_value_for_type(&field.ty));
        }
        if self.try_reset_instance_component_with_reference_graph(
            node_id,
            &descriptor.name,
            instance_reset,
        )? {
            return Ok(());
        }
        let Some(index) = self.nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };
        if !self.nodes[index].components.contains_key(&descriptor.name) {
            return Err(EditorStateError::ComponentNotAttached(
                descriptor.name.clone(),
            ));
        }

        let mut next_node = self.nodes[index].clone();
        next_node.components.insert(
            descriptor.name.clone(),
            acacia_binary::Value::Table(component_default_table(&descriptor)),
        );
        self.sweep_unreachable_references(&mut next_node)
            .map_err(|message| invalid_component_input(&descriptor.name, "", "", message))?;
        next_node.refresh_inspector_fields();

        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Reset {} on {label_name}.", descriptor.display_name);

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Reset {} on {label_name}", descriptor.display_name),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }
}
