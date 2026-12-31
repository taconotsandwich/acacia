use acacia_api_desc::FieldId;
use acacia_node::NodeFile;
use std::sync::Arc;

use super::command_state::{EditorCommand, SelectionState};
use super::field_hints::clamp_to_range;
use super::field_kinds::is_unsettable;
use super::field_values::{invalid_component_input, parse_component_field_value};
use super::node_instance_overrides::{
    apply_node_asset_overrides_to_node_file, prune_overrides, read_override_delta, remove_override_field,
    remove_override_field_canonical, set_override_field, set_override_field_canonical,
};
use super::node_instances::ExpansionMeta;
use super::{EditorState, EditorStateError};
use acacia_editor_protocol::field_path::FieldPathSeg;

/// How an override delta for one `component.field` is stored on the authored
/// instance node, mirroring the component's storage form in its source file.
enum OverrideDeltaTarget {
    /// Editor-authored source: `components.<component-name>.<field-name>`.
    Named,
    /// Canonical imported-fragment source:
    /// `components.<descriptor-id>.fields.<field-id>`.
    Canonical { storage_key: String, field_id: String },
}

impl EditorState {
    /// Parse `value` for a component field by its type in the manifest,
    /// clamped to the field's `Range`.
    fn parse_component_field(
        &self,
        component: &str,
        field: &str,
        value: &str,
    ) -> Result<acacia_binary::Value, EditorStateError> {
        let descriptor = self
            .find_component_descriptor(component)
            .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
        let ty = &descriptor
            .fields
            .iter()
            .find(|candidate| candidate.name == field)
            .ok_or_else(|| EditorStateError::UnknownComponentField {
                component: component.to_string(),
                field: field.to_string(),
            })?
            .ty;
        let parsed = parse_component_field_value(ty, value, component, field)?;
        let path = [FieldPathSeg::Key(field.to_string())];
        Ok(clamp_to_range(&descriptor.fields, &path, parsed))
    }

    /// Resolve how an override delta on `component.field` must be encoded for
    /// the expanded node described by `meta`: components decoded from a
    /// canonical fragment write back under their canonical storage key and
    /// stable field id, everything else under friendly names.
    fn override_delta_target(
        &self,
        meta: &ExpansionMeta,
        component: &str,
        field: &str,
    ) -> Result<OverrideDeltaTarget, EditorStateError> {
        let Some(storage_key) = meta.canonical_components.get(component) else {
            return Ok(OverrideDeltaTarget::Named);
        };
        let descriptor = self
            .find_component_descriptor(component)
            .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
        Ok(OverrideDeltaTarget::Canonical {
            storage_key: storage_key.clone(),
            field_id: FieldId::from_component_field(&descriptor.key, field).to_string(),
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
        let is_unsettable = self
            .find_component_descriptor(component)
            .and_then(|descriptor| descriptor.fields.iter().find(|candidate| candidate.name == field))
            .is_some_and(is_unsettable);
        if value.trim().is_empty() && is_unsettable {
            let baseline = meta
                .source_baseline_components
                .get(component)
                .and_then(acacia_binary::Value::as_table)
                .and_then(|table| table.get(field));
            if baseline.is_some() {
                return Err(invalid_component_input(
                    component,
                    field,
                    value,
                    "cannot unset a field that the node asset source sets",
                ));
            }
            let target = self.override_delta_target(meta, component, field)?;
            return self.apply_override_delta(
                &meta.instance_root_id,
                &meta.source_node_key,
                component,
                field,
                target,
                None,
                "Override",
            );
        }
        let parsed = self.parse_component_field(component, field, value)?;
        self.set_instance_override_value(meta, component, field, parsed)
    }

    pub(super) fn set_instance_override_value(
        &mut self,
        meta: &ExpansionMeta,
        component: &str,
        field: &str,
        parsed: acacia_binary::Value,
    ) -> Result<(), EditorStateError> {
        let field_ty = self
            .find_component_descriptor(component)
            .and_then(|descriptor| descriptor.fields.iter().find(|candidate| candidate.name == field))
            .map(|descriptor| descriptor.ty.clone());
        let parsed = match &field_ty {
            Some(ty) => acacia_node::normalize_component_field_value(ty, &parsed),
            None => parsed,
        };
        let baseline = meta
            .source_baseline_components
            .get(component)
            .and_then(acacia_binary::Value::as_table)
            .and_then(|table| table.get(field))
            .map(|value| match &field_ty {
                Some(ty) => acacia_node::normalize_component_field_value(ty, value),
                None => value.clone(),
            });
        let delta = if baseline.as_ref() == Some(&parsed) {
            None
        } else {
            Some(parsed)
        };
        let target = self.override_delta_target(meta, component, field)?;
        self.apply_override_delta(
            &meta.instance_root_id,
            &meta.source_node_key,
            component,
            field,
            target,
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
        if self.try_revert_instance_script_field(entity, component, field)? {
            return Ok(());
        }
        if self.try_revert_instance_component_reference(entity, component, field)? {
            return Ok(());
        }
        let meta = self
            .expansion
            .get(entity)
            .cloned()
            .ok_or(EditorStateError::NoSelectedNode)?;
        let field = if matches!(component, "Tags" | "acacia.core.Tags") && field.starts_with("names[") {
            "names"
        } else if super::classification_fields::collider_component(component)
            && (field.starts_with("filter.") || field == "__collision_preset")
        {
            "filter"
        } else {
            field
        };
        let target = self.override_delta_target(&meta, component, field)?;
        self.apply_override_delta(
            &meta.instance_root_id,
            &meta.source_node_key,
            component,
            field,
            target,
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
            .ok_or(EditorStateError::NoSelectedNode)?;
        let Some(index) = self.nodes.iter().position(|node| node.id == root_id) else {
            return Err(EditorStateError::NoSelectedNode);
        };
        let Some(existing) = self.nodes[index].overrides.as_ref() else {
            return Ok(());
        };
        let _ = read_override_delta(Some(existing), &root_id)?;
        let mut next_root = (*self.nodes[index]).clone();
        next_root.overrides = None;
        next_root.refresh_inspector_fields();
        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = Arc::new(next_root);
        after.viewport_status = format!("Reverted all overrides on {label_name}.");
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Revert all overrides on {label_name}"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    /// Build a node_asset asset file with the selected instance's field overrides
    /// merged into the source asset. This is the prepare half of Apply: the
    /// session writes the returned file, then calls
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
        let mut node_asset = self.resolve_node_asset_source(&path)?;
        if let Some(overrides) = self.nodes[index].overrides.as_ref() {
            apply_node_asset_overrides_to_node_file(&mut node_asset, overrides).map_err(|message| {
                EditorStateError::InvalidNodeAssetSource {
                    path: path.clone(),
                    message,
                }
            })?;
        }
        Ok((path, node_asset))
    }

    /// Complete a successful Apply as one undo step: clear the instance's
    /// overrides and hold `node_asset` as the node asset `path` every
    /// instance of it reads. Undo puts back both.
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
        if let Some(existing) = self.nodes[index].overrides.as_ref() {
            let _ = read_override_delta(Some(existing), &root_id)?;
        }
        let mut after = self.current_world_state();
        Arc::make_mut(&mut after.nodes[index]).overrides = None;
        Arc::make_mut(&mut after.nodes[index]).refresh_inspector_fields();
        after.viewport_status = format!("Applied overrides to {path}.");
        let sources_before = self.node_asset_sources.clone();
        let mut sources_after = sources_before.clone();
        sources_after.insert(path.clone(), node_asset);
        self.execute_command(EditorCommand::WorldAndSources {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Apply overrides to {path}"),
            before: self.current_world_state(),
            after,
            sources_before,
            sources_after,
        });
        Ok(())
    }

    /// Replace one node instance with its currently expanded nodes and clear
    /// node_asset linkage, as one undo step. Single-level only: nested
    /// node_asset links inside the source asset remain authored as regular
    /// nested instance nodes.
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
            .ok_or(EditorStateError::NoSelectedNode)?;
        if let Some(existing) = self.nodes[root_index].overrides.as_ref() {
            let _ = read_override_delta(Some(existing), &root_id)?;
        }
        let mut replacement = self
            .expanded_nodes
            .iter()
            .filter(|node| {
                self.expansion
                    .get(&node.id)
                    .is_some_and(|meta| meta.instance_root_id == root_id)
            })
            .map(|node| (**node).clone())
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
        let label_name = self.nodes[root_index].label_for_status();
        let mut after = self.current_world_state();
        after
            .nodes
            .splice(root_index..=root_index, replacement.into_iter().map(Arc::new));
        after.selection = SelectionState::node(entity.to_string());
        after.viewport_status = "Unpacked node instance.".to_string();
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Unpack {label_name}"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    /// Shared writer for override deltas: `value = Some(..)` records an override,
    /// `None` removes it (and prunes now-empty delta tables). `target` picks the
    /// stored encoding; `component`/`field` remain the friendly names used for
    /// status text and command labels.
    #[allow(clippy::too_many_arguments)]
    fn apply_override_delta(
        &mut self,
        root_id: &str,
        node_key: &str,
        component: &str,
        field: &str,
        target: OverrideDeltaTarget,
        value: Option<acacia_binary::Value>,
        verb: &str,
    ) -> Result<(), EditorStateError> {
        let Some(index) = self.nodes.iter().position(|node| node.id == root_id) else {
            return Err(EditorStateError::NoSelectedNode);
        };
        let mut overrides = read_override_delta(self.nodes[index].overrides.as_ref(), root_id)?;
        match (value, &target) {
            (Some(value), OverrideDeltaTarget::Named) => {
                set_override_field(&mut overrides, node_key, component, field, value);
            }
            (Some(value), OverrideDeltaTarget::Canonical { storage_key, field_id }) => {
                set_override_field_canonical(&mut overrides, node_key, storage_key, field_id, value);
            }
            (None, OverrideDeltaTarget::Named) => {
                remove_override_field(&mut overrides, node_key, component, field);
            }
            (None, OverrideDeltaTarget::Canonical { storage_key, field_id }) => {
                remove_override_field_canonical(&mut overrides, node_key, storage_key, field_id);
            }
        }
        prune_overrides(&mut overrides);
        let next_overrides = if overrides.is_empty() { None } else { Some(overrides) };
        if next_overrides == self.nodes[index].overrides {
            return Ok(());
        }
        let mut next_root = (*self.nodes[index]).clone();
        next_root.overrides = next_overrides;
        next_root.refresh_inspector_fields();
        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = Arc::new(next_root);
        after.viewport_status = format!("{verb} {label_name} {component}.{field}.");
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("{verb} {label_name} {component}.{field}"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }
}
