use acacia_node::TransformData2D;
use uuid::Uuid;

use super::command_state::{EditorCommand, SelectionState};
use super::component_tables::component_default_table;
use super::console::ConsoleEntry;
use super::node_placement::{DimensionEdgeFraming, NewNodeParent};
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
        self.create_node_with_preset_and_field(
            base_name,
            components,
            dimension,
            None,
            None,
            NewNodeParent::SelectionOrTopLevel,
        )
    }

    /// Create a MeshFilter3D + MeshRenderer3D node in ONE undoable command,
    /// pre-seeding `MeshFilter3D.Mesh` with `mesh_asset_id` (dogfood finding E9's
    /// mesh-primitive track: Node > Create had camera and UI presets but no
    /// mesh-primitive node, though asset-only primitive-mesh creation already
    /// existed). `component_default_table` always defaults an AssetRef field to
    /// empty/NIL, so a bare `create_node_with_preset` call here would create a
    /// node whose mesh silently does not render (the same invisible-node failure
    /// class as an empty light gizmo) -- seeding the field at creation time keeps
    /// asset creation (a project-layer, non-undoable disk write, exactly like
    /// `create_material`/`create_primitive_mesh`) and the resulting node edit as
    /// two steps, but the node edit itself stays a single undo step.
    pub fn create_primitive_mesh_node(
        &mut self,
        base_name: &str,
        mesh_asset_id: &str,
    ) -> Result<String, EditorStateError> {
        self.create_node_with_preset_and_field(
            base_name,
            &["MeshFilter3D", "MeshRenderer3D"],
            NodeDimension::D3,
            Some(("MeshFilter3D", "Mesh", mesh_asset_id)),
            None,
            NewNodeParent::SelectionOrTopLevel,
        )
    }

    /// Create a MeshFilter3D + MeshRenderer3D node referencing an ALREADY-EXISTING
    /// mesh/model asset, seeding `MeshFilter3D.Mesh` with `mesh_asset_id`, as ONE
    /// undoable command. Unlike [`Self::create_primitive_mesh_node`] this writes
    /// NO asset -- the dropped asset already lives on disk (drag-to-instantiate
    /// fallback for an imported model that emitted no `node.acacia` sibling, or a
    /// bare mesh asset). Otherwise identical to the primitive path: the same
    /// two-component preset with the mesh field pre-seeded so the node renders
    /// instead of showing an empty MeshFilter3D.
    pub fn create_mesh_node_for_existing_asset(
        &mut self,
        base_name: &str,
        mesh_asset_id: &str,
        parent: NewNodeParent<'_>,
    ) -> Result<String, EditorStateError> {
        self.create_node_with_preset_and_field(
            base_name,
            &["MeshFilter3D", "MeshRenderer3D"],
            NodeDimension::D3,
            Some(("MeshFilter3D", "Mesh", mesh_asset_id)),
            None,
            parent,
        )
    }

    /// [`Self::create_mesh_node_for_existing_asset`] seeded at a drop `position`
    /// (viewport drop). Sets the new 3D node's position the same way
    /// `instantiate_node_asset_at` places an instanced node at the drop point.
    pub fn create_mesh_node_for_existing_asset_at(
        &mut self,
        base_name: &str,
        mesh_asset_id: &str,
        position: [f32; 3],
    ) -> Result<String, EditorStateError> {
        self.create_node_with_preset_and_field(
            base_name,
            &["MeshFilter3D", "MeshRenderer3D"],
            NodeDimension::D3,
            Some(("MeshFilter3D", "Mesh", mesh_asset_id)),
            Some(position),
            NewNodeParent::TopLevel,
        )
    }

    fn create_node_with_preset_and_field(
        &mut self,
        base_name: &str,
        components: &[&str],
        dimension: NodeDimension,
        field_seed: Option<(&str, &str, &str)>,
        position: Option<[f32; 3]>,
        parent: NewNodeParent<'_>,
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

        let mut parent_id = self.resolve_new_node_parent(parent)?;
        if let Some(selected_parent) = parent_id.clone() {
            if let Err(error) = self.check_dimension_edge(
                DimensionEdgeFraming::Create,
                dimension,
                Some(&selected_parent),
            ) {
                if parent != NewNodeParent::SelectionOrTopLevel {
                    return Err(error);
                }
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

        // A drop position only applies to a 3D node's `position` field; every
        // other kind (and the un-positioned callers) stay at the origin, keeping
        // the existing preset paths byte-identical.
        let seed_position = match (dimension, position) {
            (NodeDimension::D3, Some(position)) => position,
            _ => [0.0, 0.0, 0.0],
        };
        let mut node = Node::new_with_dimension(node_id.clone(), node_name.clone(), dimension)
            .with_parent_id(parent_id)
            .with_order(order)
            .with_transform(seed_position, [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0]);
        if dimension == NodeDimension::D2 {
            node = node.with_transform_2d(TransformData2D::default());
        }
        validate_node_transform(&node)?;
        for descriptor in &descriptors {
            node.components.insert(
                descriptor.name.clone(),
                acacia_binary::Value::Table(component_default_table(descriptor)),
            );
        }
        if let Some((component, field, value)) = field_seed {
            if let Some(acacia_binary::Value::Table(table)) = node.components.get_mut(component) {
                table.insert(
                    field.to_string(),
                    acacia_binary::Value::String(value.to_string()),
                );
            }
        }
        node.refresh_inspector_fields();

        let mut after_nodes = self.nodes.clone();
        after_nodes.push(node);

        let mut after = self.current_world_state();
        after.nodes = after_nodes;
        after.selection = SelectionState::node(node_id);
        after.viewport_status = format!("Created node: {node_name}");

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Create {node_name}"),
            before: self.current_world_state(),
            after,
        });
        Ok(self.selected_node_id.clone())
    }
}
