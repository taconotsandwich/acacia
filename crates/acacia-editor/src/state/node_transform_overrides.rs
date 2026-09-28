use super::command_state::{EditorCommand, SelectionState, WorldState};
use super::node_instance_overrides::{
    prune_overrides, remove_override_transform, set_override_transform,
    transform_2d_override_table, transform_3d_override_table, v1_override_delta,
};
use super::node_instances::ExpansionMeta;
use super::{EditorState, EditorStateError, Node, NodeDimension};

impl EditorState {
    fn transform_override_delta_for(
        &self,
        meta: &ExpansionMeta,
        node: &Node,
    ) -> Result<(String, Option<acacia_binary::Table>), EditorStateError> {
        match node.dimension {
            NodeDimension::General => Err(EditorStateError::GeneralNodeTransform),
            NodeDimension::D3 => {
                let matches_baseline = meta.source_baseline_dimension == NodeDimension::D3
                    && node.position == meta.source_baseline_position
                    && node.rotation == meta.source_baseline_rotation
                    && node.scale == meta.source_baseline_scale
                    && node.transform_enabled() == meta.source_baseline_transform_enabled;
                let delta = (!matches_baseline).then(|| {
                    let mut table =
                        transform_3d_override_table(node.position, node.rotation, node.scale);
                    let mut metadata = acacia_binary::Table::new();
                    metadata.insert(
                        "enabled".into(),
                        acacia_binary::Value::Boolean(node.transform_enabled()),
                    );
                    table.insert(
                        acacia_node::COMPONENT_METADATA_TABLE.into(),
                        acacia_binary::Value::Table(metadata),
                    );
                    table
                });
                Ok(("transform_3d".to_string(), delta))
            }
            NodeDimension::D2 => {
                let transform_2d = node.transform_2d.clone().unwrap_or_default();
                let matches_baseline = meta.source_baseline_dimension == NodeDimension::D2
                    && meta.source_baseline_transform_2d.as_ref() == Some(&transform_2d);
                let delta = (!matches_baseline).then(|| transform_2d_override_table(&transform_2d));
                Ok(("transform_2d".to_string(), delta))
            }
        }
    }

    pub(super) fn world_state_with_instance_transform_override(
        &self,
        base: &WorldState,
        meta: &ExpansionMeta,
        node: &Node,
        viewport_status: String,
    ) -> Result<WorldState, EditorStateError> {
        let Some(index) = base
            .nodes
            .iter()
            .position(|candidate| candidate.id == meta.instance_root_id)
        else {
            return Err(EditorStateError::NoSelectedNode);
        };
        let (transform_key, delta) = self.transform_override_delta_for(meta, node)?;
        let mut overrides =
            v1_override_delta(base.nodes[index].overrides.as_ref(), &meta.instance_root_id)?;
        remove_override_transform(&mut overrides, &meta.source_node_id, "transform_2d");
        remove_override_transform(&mut overrides, &meta.source_node_id, "transform_3d");
        if let Some(delta) = delta {
            set_override_transform(&mut overrides, &meta.source_node_id, &transform_key, delta);
        }
        prune_overrides(&mut overrides);
        let next_overrides = if overrides.is_empty() {
            None
        } else {
            Some(overrides)
        };

        let mut next_root = base.nodes[index].clone();
        next_root.overrides = next_overrides;
        next_root.refresh_inspector_fields();

        let mut next = base.clone();
        next.nodes[index] = next_root;
        next.selection = SelectionState::node(node.id.clone());
        next.viewport_status = viewport_status;
        Ok(next)
    }

    pub(super) fn apply_instance_transform_override(
        &mut self,
        meta: &ExpansionMeta,
        node: &Node,
        verb: &str,
    ) -> Result<(), EditorStateError> {
        let label_name = node.label_for_status();
        let before = self.current_world_state();
        let after = self.world_state_with_instance_transform_override(
            &before,
            meta,
            node,
            format!("{verb} {label_name} transform."),
        )?;
        if after.nodes == before.nodes {
            return Ok(());
        }
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("{verb} {label_name} transform"),
            before,
            after,
        });
        Ok(())
    }
}
