use acacia_node::{
    component_table_enabled, node_instance::OverrideDelta, NodeData, NodeDimension,
    SerializedReferenceTable, TransformData2D, TransformData3D,
};
use uuid::Uuid;

use super::component_tables::{node_components_active, normalize_active_components};
use super::node_validation::transform_3d_from_transform_2d;
use super::value_format::{format_euler_degrees, format_f32, format_vec2, format_vec3};
use super::{transform_section_title, EditorStateError, InspectorField, NODE_FILE_FORMAT};

/// Resolve a `NodeData`'s authoritative kind under the strict v1 node-file rule:
/// the `dimension` key is required and authoritative, including `"general"`.
/// The engine loader rejects missing/unknown keys before runtime loading; if
/// malformed data reaches editor state, fail loudly instead of inferring a kind.
pub(super) fn resolve_node_data_dimension(node: &NodeData, format_version: u32) -> NodeDimension {
    assert_eq!(
        format_version, NODE_FILE_FORMAT,
        "unsupported node-file format_version {format_version}; expected {NODE_FILE_FORMAT}"
    );
    node.dimension
        .as_deref()
        .and_then(NodeDimension::from_serialized_key)
        .expect("strict v1 node data must carry a valid dimension")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub active: bool,
    pub parent_id: Option<String>,
    pub order: i32,
    /// The node's kind, fixed at creation and authoritative. A general node
    /// carries no transform; a 2D node carries `transform_2d`; a 3D node uses the
    /// `position`/`rotation`/`scale` fields. Tracked explicitly (never inferred
    /// from transform presence) so a general node — which has neither transform —
    /// is represented faithfully and round-trips through save/undo/redo.
    pub dimension: NodeDimension,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub transform_2d: Option<TransformData2D>,
    pub transform_3d_metadata: acacia_node::ComponentMetadata,
    pub components: acacia_binary::Table,
    pub scripts: acacia_binary::Table,
    pub refs: SerializedReferenceTable,
    pub instance: Option<String>,
    pub overrides: Option<acacia_binary::Table>,
    pub inspector_fields: Vec<InspectorField>,
}

impl Node {
    /// Create a 3D node (the editor's historical default). For an explicit kind
    /// use [`Node::new_with_dimension`].
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self::new_with_dimension(id, name, NodeDimension::D3)
    }

    /// Create a node of an explicit kind. A general node carries no transform; a
    /// 2D node still needs an identity `transform_2d` attached by the caller (see
    /// [`Node::with_transform_2d`]) to author its position table.
    pub fn new_with_dimension(
        id: impl Into<String>,
        name: impl Into<String>,
        dimension: NodeDimension,
    ) -> Self {
        let mut node = Self {
            id: id.into(),
            name: name.into(),
            active: true,
            parent_id: None,
            order: 0,
            dimension,
            position: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            transform_2d: None,
            transform_3d_metadata: Default::default(),
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
            inspector_fields: Vec::new(),
        };
        node.refresh_inspector_fields();
        node
    }

    /// Ingest a `NodeData` whose containing file is strict v1. The kind is
    /// resolved from the required `dimension` key; there is no transform-presence
    /// inference path.
    pub fn from_node_data(node: NodeData, format_version: u32) -> Self {
        let active = node_components_active(&node.components);
        let dimension = resolve_node_data_dimension(&node, format_version);
        // A general or 2D node has no 3D transform table; the editor keeps the
        // 3D position/rotation/scale at identity for those (they are unused).
        let transform_3d = node.transform_3d.unwrap_or_default();
        let mut node = Self {
            id: node.id.to_string(),
            name: node.name.to_string(),
            active,
            parent_id: node.parent.map(|value| value.to_string()),
            order: node.order,
            dimension,
            position: transform_3d.position,
            rotation: transform_3d.rotation,
            scale: transform_3d.scale,
            transform_2d: node.transform_2d,
            transform_3d_metadata: transform_3d.metadata,
            components: node.components,
            scripts: node.scripts,
            refs: node.refs,
            instance: node.instance.map(|path| path.to_string()),
            overrides: node.overrides,
            inspector_fields: Vec::new(),
        };
        node.refresh_inspector_fields();
        node
    }

    pub fn with_inspector_fields(mut self, fields: Vec<InspectorField>) -> Self {
        self.inspector_fields = fields;
        self
    }

    pub fn with_parent_id(mut self, parent_id: Option<String>) -> Self {
        self.parent_id = parent_id;
        self.refresh_inspector_fields();
        self
    }

    pub fn with_order(mut self, order: i32) -> Self {
        self.order = order;
        self.refresh_inspector_fields();
        self
    }

    pub fn with_transform(
        mut self,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> Self {
        self.position = position;
        self.rotation = rotation;
        self.scale = scale;
        self.refresh_inspector_fields();
        self
    }

    /// Attach a `transform_2d`, turning this node into a [`NodeDimension::D2`]
    /// node (the engine treats `transform_2d.is_some()` as the 2D marker). The
    /// `transform_3d` fields are left at identity; the in-memory viewport reload
    /// keys dimension on `transform_2d` and never reads them for a 2D node.
    /// Marks the node [`NodeDimension::D2`].
    pub fn with_transform_2d(mut self, transform_2d: TransformData2D) -> Self {
        self.transform_2d = Some(transform_2d);
        self.dimension = NodeDimension::D2;
        self.refresh_inspector_fields();
        self
    }

    /// The node's authoritative kind, fixed at creation. Returns the explicit
    /// marker rather than inferring from transform presence (a general node has
    /// no transform of any kind).
    pub fn dimension(&self) -> NodeDimension {
        self.dimension
    }

    /// The node's transform expressed in the 3D wire shape the protocol speaks,
    /// dimension-aware so every kind reports the truth:
    ///
    /// - **3D:** the `position`/`rotation`/`scale` fields verbatim.
    /// - **2D:** the real `transform_2d` values lifted into 3D shape via
    ///   `transform_3d_from_transform_2d` (`z = 0` position, Z-axis quaternion,
    ///   `z = 1` scale). The dead 3D fields are never read for a 2D node, so this
    ///   is the only honest 3D view of one.
    /// - **General:** `None` — a general node has no transform of any kind.
    pub fn transform_3d_shape(&self) -> Option<([f32; 3], [f32; 4], [f32; 3])> {
        match self.dimension {
            NodeDimension::D3 => Some((self.position, self.rotation, self.scale)),
            NodeDimension::D2 => {
                let transform_2d = self.transform_2d.clone().unwrap_or_default();
                Some(transform_3d_from_transform_2d(&transform_2d))
            }
            NodeDimension::General => None,
        }
    }

    pub fn to_node_data(&self) -> Result<NodeData, EditorStateError> {
        OverrideDelta::new(self.overrides.as_ref()).map_err(|source| {
            EditorStateError::InvalidNodeInstanceOverrides {
                node_id: self.id.clone(),
                source,
            }
        })?;
        let id = self
            .id
            .parse::<Uuid>()
            .map_err(|_| EditorStateError::InvalidNodeId(self.id.clone()))?;
        let parent = self
            .parent_id
            .as_ref()
            .map(|value| {
                value
                    .parse::<Uuid>()
                    .map_err(|_| EditorStateError::InvalidParentNodeId(value.clone()))
            })
            .transpose()?;

        // Emit at most one transform table, matching the node's kind: a 3D node
        // carries `transform_3d`, a 2D node carries `transform_2d` only, and a
        // general node carries neither. The `dimension` key is always written so
        // the serialized file is `format_version = 1` authoritative.
        let dimension = self.dimension;
        let transform_3d = match dimension {
            NodeDimension::D3 => Some(TransformData3D {
                metadata: self.transform_3d_metadata,
                position: self.position,
                rotation: self.rotation,
                scale: self.scale,
            }),
            NodeDimension::D2 | NodeDimension::General => None,
        };
        let transform_2d = match dimension {
            NodeDimension::D2 => self.transform_2d.clone(),
            NodeDimension::D3 | NodeDimension::General => None,
        };
        let mut components = self.components.clone();
        normalize_active_components(&mut components, self.active);
        Ok(NodeData {
            id,
            name: self.name.clone().into(),
            order: self.order,
            parent,
            dimension: Some(dimension.as_serialized_key().into()),
            transform_3d,
            transform_2d,
            components,
            scripts: self.scripts.clone(),
            refs: self.refs.clone(),
            instance: self.instance.clone().map(Into::into),
            overrides: self.overrides.clone(),
        })
    }

    pub(super) fn refresh_inspector_fields(&mut self) {
        let parent = self.parent_id.clone().unwrap_or_else(|| "root".to_string());
        let mut fields = vec![
            InspectorField::new("Node", "Id", self.id.clone()),
            InspectorField::new("Node", "Parent", parent),
            InspectorField::new("Node", "Order", self.order.to_string()),
        ];
        // The Transform section's shape follows the node's kind:
        // - General: no Transform section at all (no transform of any kind).
        // - 2D: a native 2D section — `vec2` Position/Scale and a scalar Rotation
        //   row (radians, matching the engine's planar convention and the wire),
        //   sourced from `transform_2d` rather than the unused 3D fields.
        // - 3D: the historical `vec3` Position/Scale and `quat` Rotation rows.
        // The 2D and 3D rows share the same `position`/`rotation`/`scale` field
        // keys, so both commit through the one `edit-transform-field` write path;
        // the explicit 2D widget kinds keep the shell from inferring the 3D shape.
        match self.dimension {
            NodeDimension::General => {}
            NodeDimension::D2 => {
                let transform_2d = self.transform_2d.clone().unwrap_or_default();
                let group = transform_section_title(NodeDimension::D2);
                fields.extend([
                    InspectorField::new(group, "Position", format_vec2(transform_2d.position))
                        .editable_with_kind("position", "vec2"),
                    InspectorField::new(group, "Rotation", format_f32(transform_2d.rotation))
                        .editable_with_kind("rotation", "text"),
                    InspectorField::new(group, "Scale", format_vec2(transform_2d.scale))
                        .editable_with_kind("scale", "vec2"),
                ]);
            }
            NodeDimension::D3 => {
                let group = transform_section_title(NodeDimension::D3);
                fields.extend([
                    InspectorField::new(group, "Position", format_vec3(self.position))
                        .editable_with_key("position"),
                    // Rotation is stored as a quaternion but edited as Euler degrees;
                    // "euler" pins the 3-channel
                    // widget so the shell never infers the raw 4-channel quat shape.
                    InspectorField::new(group, "Rotation", format_euler_degrees(self.rotation))
                        .editable_with_kind("rotation", "euler"),
                    InspectorField::new(group, "Scale", format_vec3(self.scale))
                        .editable_with_key("scale"),
                ]);
            }
        }
        self.inspector_fields = fields;
    }

    pub(super) fn label_for_status(&self) -> String {
        if self.name.is_empty() {
            format!("node {}", self.id)
        } else {
            self.name.clone()
        }
    }

    pub fn transform_enabled(&self) -> bool {
        match self.dimension {
            NodeDimension::D3 => self.transform_3d_metadata.enabled,
            NodeDimension::D2 => self
                .transform_2d
                .as_ref()
                .is_none_or(|t| t.metadata.enabled),
            NodeDimension::General => true,
        }
    }

    pub fn script_enabled(&self, script_name: &str) -> bool {
        self.scripts
            .get(script_name)
            .and_then(acacia_binary::Value::as_table)
            .map(component_table_enabled)
            .unwrap_or(true)
    }
}
