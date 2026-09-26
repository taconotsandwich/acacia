use acacia_node::{component_table_enabled, set_component_table_enabled, COMPONENT_METADATA_TABLE};

use super::command_state::{EditorCommand, SelectionState};
use super::node_instance_overrides::{
    prune_overrides, remove_override_owner_field, set_override_owner_field, v1_override_delta,
};
use super::{EditorState, EditorStateError, Node, NodeDimension};

impl EditorState {
    pub fn set_section_enabled_on_node(
        &mut self,
        node_id: &str,
        section: &str,
        enabled: bool,
    ) -> Result<(), EditorStateError> {
        let node = self
            .expanded_nodes
            .iter()
            .find(|node| node.id == node_id)
            .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?
            .clone();
        let script = section.strip_prefix("script:");
        let transform = super::inspector::is_transform_group(section);
        let mut changed = node.clone();
        if transform {
            if section != super::transform_section_title(node.dimension) {
                return Err(EditorStateError::GeneralNodeTransform);
            }
            if node.transform_enabled() == enabled {
                return Ok(());
            }
            match node.dimension {
                NodeDimension::D3 => changed.transform_3d_metadata.enabled = enabled,
                NodeDimension::D2 => {
                    changed
                        .transform_2d
                        .get_or_insert_with(Default::default)
                        .metadata
                        .enabled = enabled
                }
                NodeDimension::General => return Err(EditorStateError::GeneralNodeTransform),
            }
        } else {
            let table = section_table_mut(&mut changed, script, section)?;
            if component_table_enabled(table) == enabled {
                return Ok(());
            }
            set_component_table_enabled(table, enabled);
        }
        let meta = self.expansion.get(node_id).cloned();
        if transform {
            if let Some(meta) = meta.as_ref().filter(|meta| meta.source_node_key != "self") {
                return self.apply_instance_transform_override(
                    meta,
                    &changed,
                    if enabled { "Enable" } else { "Disable" },
                );
            }
        }
        let root = meta
            .as_ref()
            .map_or_else(|| node_id.to_string(), |meta| meta.instance_root_id.clone());
        let index = self
            .nodes
            .iter()
            .position(|node| node.id == root)
            .ok_or_else(|| EditorStateError::InvalidNodeId(root.to_string()))?;
        let mut after = self.current_world_state();
        if let Some(meta) = meta.filter(|_| !transform) {
            let mut overrides = v1_override_delta(self.nodes[index].overrides.as_ref(), &root)?;
            let (owners, owner, baseline) = if let Some(script) = script {
                ("scripts", script, &meta.source_baseline_scripts)
            } else {
                (
                    "components",
                    meta.canonical_components
                        .get(section)
                        .map_or(section, String::as_str),
                    &meta.source_baseline_components,
                )
            };
            let baseline_enabled = baseline
                .get(script.unwrap_or(section))
                .and_then(acacia_binary::Value::as_table)
                .map(component_table_enabled)
                .unwrap_or(true);
            if baseline_enabled == enabled {
                remove_override_owner_field(
                    &mut overrides,
                    &meta.source_node_key,
                    owners,
                    owner,
                    COMPONENT_METADATA_TABLE,
                );
            } else {
                let metadata = acacia_binary::Table::from_iter([(
                    "enabled".to_string(),
                    acacia_binary::Value::Boolean(enabled),
                )]);
                set_override_owner_field(
                    &mut overrides,
                    &meta.source_node_key,
                    owners,
                    owner,
                    COMPONENT_METADATA_TABLE,
                    acacia_binary::Value::Table(metadata),
                );
            }
            prune_overrides(&mut overrides);
            after.nodes[index].overrides = (!overrides.is_empty()).then_some(overrides);
        } else if transform {
            after.nodes[index].transform_3d_metadata = changed.transform_3d_metadata;
            if changed.dimension == NodeDimension::D2 {
                after.nodes[index].transform_2d = changed.transform_2d;
            }
        } else {
            after.nodes[index] = changed;
        }
        after.nodes[index].refresh_inspector_fields();
        after.selection = SelectionState::node(node_id.to_string());
        let verb = if enabled { "Enable" } else { "Disable" };
        let label = format!("{verb} {section} on {}", node.label_for_status());
        after.viewport_status = format!("{label}.");
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label,
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }
}

fn section_table_mut<'a>(
    node: &'a mut Node,
    script: Option<&str>,
    section: &str,
) -> Result<&'a mut acacia_binary::Table, EditorStateError> {
    if let Some(script) = script {
        node.scripts
            .get_mut(script)
            .and_then(acacia_binary::Value::as_table_mut)
            .ok_or_else(|| EditorStateError::UnknownScript {
                script: script.to_string(),
            })
    } else {
        node.components
            .get_mut(section)
            .and_then(acacia_binary::Value::as_table_mut)
            .ok_or_else(|| EditorStateError::UnknownComponent(section.to_string()))
    }
}
