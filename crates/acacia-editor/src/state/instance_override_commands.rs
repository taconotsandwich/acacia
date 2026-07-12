use acacia_api_desc::FieldType;
use acacia_node::NodeFile;

use super::command_state::{EditorCommand, SelectionState};
use super::field_values::parse_component_field_value;
use super::node_instance_overrides::{
    apply_node_asset_overrides_to_node_file, prune_overrides, remove_override_field,
    set_override_field,
};
use super::node_instances::ExpansionMeta;
use super::{EditorState, EditorStateError};

impl EditorState {
    /// Resolve a component field's [`FieldType`] from the manifest.
    fn component_field_type(
        &self,
        component: &str,
        field: &str,
    ) -> Result<FieldType, EditorStateError> {
        let descriptor = self
            .find_component_descriptor(component)
            .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
        descriptor
            .fields
            .iter()
            .find(|candidate| candidate.name == field)
            .map(|candidate| candidate.ty.clone())
            .ok_or_else(|| EditorStateError::UnknownComponentField {
                component: component.to_string(),
                field: field.to_string(),
            })
    }

    /// Record (or clear) a component-field override on the node instance that
    /// owns the expanded node described by `meta`. Writing a value equal to the
    /// node_asset baseline removes the delta (auto-revert), keeping the stored
    /// `overrides` table minimal.
    pub(super) fn set_instance_override_field(
        &mut self,
        meta: &ExpansionMeta,
        component: &str,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        let field_ty = self.component_field_type(component, field)?;
        let parsed = parse_component_field_value(&field_ty, value, component, field)?;
        let baseline = meta
            .source_baseline_components
            .get(component)
            .and_then(toml::Value::as_table)
            .and_then(|table| table.get(field))
            .cloned();
        let delta = if baseline.as_ref() == Some(&parsed) {
            None
        } else {
            Some(parsed)
        };
        self.apply_override_delta(
            &meta.instance_root_id,
            &meta.source_node_key,
            component,
            field,
            delta,
            "Override",
        )
    }

    /// Revert a single overridden property on a node instance back to its
    /// node_asset baseline by removing the delta. `entity` may be the instance root
    /// or any expanded descendant.
    pub fn revert_instance_property(
        &mut self,
        entity: &str,
        component: &str,
        field: &str,
    ) -> Result<(), EditorStateError> {
        if self.try_revert_instance_component_reference(entity, component, field)? {
            return Ok(());
        }
        let meta = self
            .expansion
            .get(entity)
            .cloned()
            .ok_or_else(|| EditorStateError::NoSelectedNode)?;
        self.apply_override_delta(
            &meta.instance_root_id,
            &meta.source_node_key,
            component,
            field,
            None,
            "Revert",
        )
    }

    /// Drop every override on the node instance owning `entity`, restoring the
    /// instance entirely to the node_asset.
    pub fn revert_all_instance_overrides(&mut self, entity: &str) -> Result<(), EditorStateError> {
        let root_id = self
            .expansion
            .get(entity)
            .map(|meta| meta.instance_root_id.clone())
            .ok_or_else(|| EditorStateError::NoSelectedNode)?;
        let Some(index) = self.nodes.iter().position(|node| node.id == root_id) else {
            return Err(EditorStateError::NoSelectedNode);
        };
        if self.nodes[index].overrides.is_none() {
            return Ok(());
        }
        let mut next_root = self.nodes[index].clone();
        next_root.overrides = None;
        next_root.refresh_inspector_fields();
        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_root;
        after.viewport_status = format!("Reverted all overrides on {label_name}.");
        self.execute_command(EditorCommand::World {
            label: format!("Revert all overrides on {label_name}"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    /// Build a node_asset asset file with the selected instance's field overrides
    /// merged into the source asset. This is the prepare half of Apply: the
    /// service writes the returned file, then calls
    /// [`Self::finish_apply_node_asset_overrides`] to update editor state.
    pub fn applied_node_asset_file_for_instance(
        &mut self,
        entity: &str,
    ) -> Result<(String, NodeFile), EditorStateError> {
        let root_id = self
            .expansion
            .get(entity)
            .map(|meta| meta.instance_root_id.clone())
            .ok_or_else(|| EditorStateError::NotNodeInstance(entity.to_string()))?;
        let Some(index) = self.nodes.iter().position(|node| node.id == root_id) else {
            return Err(EditorStateError::NoSelectedNode);
        };
        let path = self.nodes[index]
            .instance
            .clone()
            .ok_or_else(|| EditorStateError::NotNodeInstance(entity.to_string()))?;
        let overrides = self.nodes[index].overrides.clone().unwrap_or_default();
        let mut node_asset = self.resolve_node_asset_source(&path)?;
        apply_node_asset_overrides_to_node_file(&mut node_asset, &overrides).map_err(
            |message| EditorStateError::InvalidNodeAssetSource {
                path: path.clone(),
                message,
            },
        )?;
        Ok((path, node_asset))
    }

    /// Complete a successful Apply by clearing the instance's overrides and
    /// refreshing the node_asset cache. Apply is intentionally not undoable.
    pub fn finish_apply_node_asset_overrides(
        &mut self,
        entity: &str,
        path: String,
        node_asset: NodeFile,
    ) -> Result<(), EditorStateError> {
        let root_id = self
            .expansion
            .get(entity)
            .map(|meta| meta.instance_root_id.clone())
            .ok_or_else(|| EditorStateError::NotNodeInstance(entity.to_string()))?;
        let Some(index) = self.nodes.iter().position(|node| node.id == root_id) else {
            return Err(EditorStateError::NoSelectedNode);
        };
        self.nodes[index].overrides = None;
        self.nodes[index].refresh_inspector_fields();
        self.node_asset_sources.insert(path.clone(), node_asset);
        self.rebuild_expanded();
        self.viewport_status = format!("Applied overrides to {path}.");
        Ok(())
    }

    /// Replace one node instance with its currently expanded nodes and clear
    /// node_asset linkage. Single-level only: nested node_asset links inside the source
    /// asset remain authored as regular nested instance nodes. Not undoable.
    pub fn unpack_node_instance(&mut self, entity: &str) -> Result<(), EditorStateError> {
        let root_id = self
            .expansion
            .get(entity)
            .map(|meta| meta.instance_root_id.clone())
            .ok_or_else(|| EditorStateError::NotNodeInstance(entity.to_string()))?;
        let root_index = self
            .nodes
            .iter()
            .position(|node| node.id == root_id)
            .ok_or_else(|| EditorStateError::NoSelectedNode)?;
        let mut replacement = self
            .expanded_nodes
            .iter()
            .filter(|node| {
                self.expansion
                    .get(&node.id)
                    .is_some_and(|meta| meta.instance_root_id == root_id)
            })
            .cloned()
            .collect::<Vec<_>>();
        if replacement.is_empty() {
            return Err(EditorStateError::NotNodeInstance(entity.to_string()));
        }
        replacement.sort_by_key(|node| {
            if node.id == root_id {
                (0_i32, node.order)
            } else {
                (1_i32, node.order)
            }
        });
        for node in &mut replacement {
            node.instance = None;
            node.overrides = None;
            node.refresh_inspector_fields();
        }
        self.nodes.splice(root_index..=root_index, replacement);
        self.rebuild_expanded();
        self.apply_selection_state(
            &SelectionState::node(entity.to_string()),
            "Unpacked node instance.",
        );
        Ok(())
    }

    /// Shared writer for override deltas: `value = Some(..)` records an override,
    /// `None` removes it (and prunes now-empty delta tables).
    fn apply_override_delta(
        &mut self,
        root_id: &str,
        node_key: &str,
        component: &str,
        field: &str,
        value: Option<toml::Value>,
        verb: &str,
    ) -> Result<(), EditorStateError> {
        let Some(index) = self.nodes.iter().position(|node| node.id == root_id) else {
            return Err(EditorStateError::NoSelectedNode);
        };
        let mut overrides = self.nodes[index].overrides.clone().unwrap_or_default();
        match value {
            Some(value) => set_override_field(&mut overrides, node_key, component, field, value),
            None => remove_override_field(&mut overrides, node_key, component, field),
        }
        prune_overrides(&mut overrides);
        let next_overrides = if overrides.is_empty() {
            None
        } else {
            Some(overrides)
        };
        if next_overrides == self.nodes[index].overrides {
            return Ok(());
        }
        let mut next_root = self.nodes[index].clone();
        next_root.overrides = next_overrides;
        next_root.refresh_inspector_fields();
        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_root;
        after.viewport_status = format!("{verb} {label_name} {component}.{field}.");
        self.execute_command(EditorCommand::World {
            label: format!("{verb} {label_name} {component}.{field}"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }
}
