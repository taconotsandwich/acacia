use acacia_node::{NodeData, NodeFile, TransformData2D};
use uuid::Uuid;

use super::command_state::{EditorCommand, SelectionState};
use super::console::ConsoleEntry;
use super::node_instances::{node_instance_name, resolve_node_asset};
use super::node_placement::DimensionEdgeFraming;
use super::{EditorState, EditorStateError, Node, NodeDimension};

impl EditorState {
    /// Insert a new node instance referencing `node_asset_path`, optionally
    /// parented to `parent_id`, select it, and record an undoable command.
    /// Returns the new node id.
    pub fn instantiate_node_asset(
        &mut self,
        node_asset_path: &str,
        parent_id: Option<String>,
    ) -> Result<String, EditorStateError> {
        self.instantiate_node_asset_internal(node_asset_path, parent_id, None)
    }

    pub fn instantiate_node_asset_at(
        &mut self,
        node_asset_path: &str,
        parent_id: Option<String>,
        position: [f32; 3],
    ) -> Result<String, EditorStateError> {
        self.instantiate_node_asset_internal(node_asset_path, parent_id, Some(position))
    }

    fn instantiate_node_asset_internal(
        &mut self,
        node_asset_path: &str,
        parent_id: Option<String>,
        position: Option<[f32; 3]>,
    ) -> Result<String, EditorStateError> {
        if self.world_document.is_none() {
            return Err(EditorStateError::NoWorldDocument);
        }
        if let Some(parent) = &parent_id {
            if !self.expanded_nodes.iter().any(|node| &node.id == parent) {
                return Err(EditorStateError::MissingParent {
                    node_id: "<new node instance>".to_string(),
                    parent_id: parent.clone(),
                });
            }
        }
        // Dimension gate: the asset's kind is its file root's kind. A general-rooted
        // asset attaches anywhere; a dimensional-rooted asset needs a same-dimension
        // parent or the file root. Route through the same shared edge guard every
        // structural path uses, so the root-attach rule lives in one place. A file
        // whose root dimension cannot be resolved is left ungated (instantiate
        // proceeds, and a deeper inconsistency surfaces at load/save).
        let asset_dim = self
            .node_asset_root_dimension(node_asset_path)
            .unwrap_or(NodeDimension::D3);
        if let Some(asset_dim) = self.node_asset_root_dimension(node_asset_path) {
            if let Err(err) = self.check_dimension_edge(
                DimensionEdgeFraming::Create,
                asset_dim,
                parent_id.as_deref(),
            ) {
                self.console_entries
                    .push(ConsoleEntry::warn(err.to_string(), "world"));
                return Err(err);
            }
        }
        let new_id = Uuid::new_v4().to_string();
        let name = node_instance_name(node_asset_path);
        let mut node = Node::new_with_dimension(&new_id, name, asset_dim);
        match (asset_dim, position) {
            (NodeDimension::D3, Some(position)) => {
                node.position = position;
            }
            (NodeDimension::D2, Some(position)) => {
                node.transform_2d = Some(TransformData2D {
                    position: [position[0], position[1]],
                    rotation: 0.0,
                    scale: [1.0, 1.0],
                });
            }
            (NodeDimension::D2, None) => {
                node.transform_2d = Some(TransformData2D::default());
            }
            (NodeDimension::General, _) | (NodeDimension::D3, None) => {}
        }
        node.parent_id = parent_id;
        node.instance = Some(node_asset_path.to_string());
        node.refresh_inspector_fields();

        let mut after = self.current_world_state();
        after.nodes.push(node);
        after.selection = SelectionState::node(new_id.clone());
        after.viewport_status = format!("Instantiated node asset {node_asset_path}.");
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Instantiate node asset {node_asset_path}"),
            before: self.current_world_state(),
            after,
        });
        Ok(new_id)
    }

    /// Whether `entity` is part of a node instance, and the node_asset path if so.
    pub fn instance_info(&self, entity: &str) -> Option<&str> {
        self.expansion
            .get(entity)
            .map(|meta| meta.source_path.as_str())
    }

    pub fn node_data_for_live_edit(&self, node_id: &str) -> Result<NodeData, EditorStateError> {
        self.expanded_nodes
            .iter()
            .find(|node| node.id == node_id)
            .or_else(|| self.nodes.iter().find(|node| node.id == node_id))
            .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?
            .to_node_data()
    }

    /// A state whose world is `node` alone, at its root: a node only the
    /// running game holds. It keeps the project, descriptors and behaviors
    /// the node setters read, so they edit the node as they edit an authored
    /// one, and nothing done to it reaches this state or its history. A live
    /// edit sends the game only the part of the node it names, so the parent
    /// the node loses here never reaches the game.
    pub(crate) fn for_running_node(&self, mut node: Node) -> Self {
        node.parent_id = None;
        let mut state = Self {
            project_path: self.project_path.clone(),
            script_behaviors: self.script_behaviors.clone(),
            managed_script_behaviors: self.managed_script_behaviors.clone(),
            native_script_behaviors: self.native_script_behaviors.clone(),
            component_manifest: self.component_manifest.clone(),
            reference_type_defaults: self.reference_type_defaults.clone(),
            reference_owner_layouts: self.reference_owner_layouts.clone(),
            reference_schema: self.reference_schema.clone(),
            nodes: vec![node].into(),
            ..Self::default()
        };
        state.rebuild_expanded();
        state
    }

    pub(super) fn resolve_node_asset_source(
        &mut self,
        path: &str,
    ) -> Result<NodeFile, EditorStateError> {
        resolve_node_asset(
            self.project_path.as_str(),
            &mut self.node_asset_sources,
            path,
        )
        .map_err(|_| EditorStateError::NodeAssetSourceUnavailable(path.to_string()))
    }
}
