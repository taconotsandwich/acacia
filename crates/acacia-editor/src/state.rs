use std::collections::{HashMap, HashSet};
use std::path::Path;

use acacia_api_desc::{ComponentDescriptor, DescriptorManifest, DescriptorValue, FieldType};
use acacia_node::{
    expand_instance, script_table_enabled, set_script_table_enabled, NodeData, NodeError, NodeFile,
    NodeHeader, NodeSettings, PrefabResolver, Transform2DData, Transform3DData,
    SCRIPT_METADATA_TABLE,
};
use uuid::Uuid;

const MAX_NODE_NAME_LEN: usize = 256;
const EDITOR_METADATA_COMPONENT: &str = "__editor";

#[derive(Debug, thiserror::Error)]
pub enum EditorStateError {
    #[error("no editable world document is loaded")]
    NoSceneDocument,

    #[error("no world node is selected")]
    NoSelectedNode,

    #[error("invalid node id '{0}'")]
    InvalidNodeId(String),

    #[error("invalid parent node id '{0}'")]
    InvalidParentNodeId(String),

    #[error("world must contain at least one root node, found {0}")]
    InvalidRootCount(usize),

    #[error("node id '{0}' appears more than once")]
    DuplicateNodeId(String),

    #[error("node '{node_id}' references missing parent '{parent_id}'")]
    MissingParent { node_id: String, parent_id: String },

    #[error("node hierarchy contains a cycle involving '{0}'")]
    CyclicHierarchy(String),

    #[error("node '{node_id}' has invalid name: {message}")]
    InvalidNodeName { node_id: String, message: String },

    #[error("node '{node_id}' has invalid transform: {message}")]
    InvalidTransform { node_id: String, message: String },

    #[error("invalid transform value '{value}': {message}")]
    InvalidTransformInput { value: String, message: String },

    #[error("invalid script name '{0}'")]
    InvalidScriptName(String),

    #[error("compiled script '{0}' was not found in the script manifest")]
    MissingScriptBehavior(String),

    #[error("compiled script short name '{short_name}' is ambiguous: {matches}")]
    AmbiguousScriptBehavior { short_name: String, matches: String },

    #[error("compiled script discovery is unavailable: {0}")]
    ScriptBehaviorDiscoveryUnavailable(String),

    #[error("component '{0}' is not in the descriptor manifest")]
    UnknownComponent(String),

    #[error("component '{component}' has no field '{field}'")]
    UnknownComponentField { component: String, field: String },

    #[error("component '{0}' is not attached to the selected node")]
    ComponentNotAttached(String),

    #[error("invalid value '{value}' for {component}.{field}: {message}")]
    InvalidComponentInput {
        component: String,
        field: String,
        value: String,
        message: String,
    },

    #[error("script '{script}' is not attached to the selected node")]
    UnknownScript { script: String },

    #[error("script '{script}' is not stored as a field table")]
    InvalidScriptTable { script: String },

    #[error("script '{script}' has no field '{field}'")]
    UnknownScriptField { script: String, field: String },

    #[error("invalid value '{value}' for {script}.{field}: {message}")]
    InvalidScriptFieldValue {
        script: String,
        field: String,
        value: String,
        message: String,
    },

    #[error(
        "cannot reparent {child} ({child_dim}) under {parent} ({parent_dim}): \
         2D and 3D nodes may not share a parent/child edge"
    )]
    MixedDimensionReparent {
        child: String,
        child_dim: &'static str,
        parent: String,
        parent_dim: &'static str,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorTool {
    Select,
    Move,
    Rotate,
    Scale,
}

impl EditorTool {
    pub fn from_id(value: &str) -> Option<Self> {
        match value {
            "select" => Some(Self::Select),
            "move" => Some(Self::Move),
            "rotate" => Some(Self::Rotate),
            "scale" => Some(Self::Scale),
            _ => None,
        }
    }

    pub fn id(&self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::Move => "move",
            Self::Rotate => "rotate",
            Self::Scale => "scale",
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Move => "Move",
            Self::Rotate => "Rotate",
            Self::Scale => "Scale",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConsoleLevel {
    Info,
    Warn,
    Error,
}

impl ConsoleLevel {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Warn => "Warn",
            Self::Error => "Error",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InspectorField {
    pub group: String,
    pub name: String,
    pub value: String,
    /// Whether the UI should render an editable widget for this row. The
    /// intrinsic Transform rows and editable component fields opt in; read-only
    /// rows (Node Id/Parent/Order, scripts, non-inline field types) stay false.
    pub editable: bool,
    /// Stable key the editable widget passes back when committing an edit. For
    /// Transform rows this is "position"/"rotation"/"scale"; for component rows
    /// it is the descriptor field NAME. Empty for non-editable rows.
    pub field_key: String,
    /// Component key this row edits, equal to the descriptor name and the
    /// `node.components` table key. Empty for Transform/intrinsic rows, which
    /// routes the UI to `edit-transform-field` instead of `edit-component-field`.
    pub component: String,
    /// Which Slint widget renders this row: "bool", "enum", "text", vector
    /// kinds, "color", "asset", "node", or "none" (read-only). Derived from
    /// the field's [`FieldType`].
    pub editor_kind: String,
    /// Variant labels for an "enum" row; empty otherwise.
    pub enum_variants: Vec<String>,
    /// Whether this row edits a serialized C# script field rather than a
    /// component field. Script rows route commits through `edit-script-field`
    /// instead of `edit-component-field`; the `component` slot carries the
    /// script key. False for all intrinsic/Transform/component rows.
    pub is_script: bool,
    /// Whether this field's effective value differs from the prefab baseline.
    /// Always false for nodes that are not part of a prefab instance.
    pub is_overridden: bool,
    /// The prefab baseline value (formatted) shown when reverting an override;
    /// `None` unless `is_overridden` is true.
    pub revert_value: Option<String>,
    /// For an expanded array element row, the element's index in the array
    /// (`0`-based); the array-header row and every non-array row use `-1`. The
    /// shell pairs this with `field_key`'s `name[i]` path to route element edits.
    pub array_index: i32,
    /// For an "asset" reference row, the descriptor key of the asset type the
    /// field expects (e.g. `"Texture"`, `"Material"`), taken from
    /// [`FieldType::AssetRef`]'s `asset_type`. Drives the reference picker's
    /// kind-aware filtering. `None` when the field accepts any asset (a bare
    /// `AssetRef`, a material-slot reference, or a script reference) or for any
    /// non-asset row.
    pub asset_type: Option<String>,
}

impl InspectorField {
    pub fn new(
        group: impl Into<String>,
        name: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        Self {
            group: group.into(),
            name: name.into(),
            value: value.into(),
            editable: false,
            field_key: String::new(),
            component: String::new(),
            editor_kind: "none".to_string(),
            enum_variants: Vec::new(),
            is_script: false,
            is_overridden: false,
            revert_value: None,
            array_index: -1,
            asset_type: None,
        }
    }

    /// Mark this row as an editable Transform row and attach the key its widget
    /// reports on commit. Leaves `component` empty so the UI routes the commit
    /// through `edit-transform-field`; Transform fields render as text.
    pub fn editable_with_key(mut self, key: &str) -> Self {
        self.editable = true;
        self.field_key = key.to_string();
        self.editor_kind = "text".to_string();
        self
    }
}

/// Map a [`FieldType`] to the widget kind the inspector renders, the enum
/// variants (empty unless the type is an enum), and whether the row is editable.
/// Inline-uneditable types (`Table`/`Array`/`Bytes`/`Custom`) degrade to a
/// read-only "none" row so their presence is never hidden.
pub(crate) fn editor_kind_for_field(ty: &FieldType) -> (&'static str, Vec<String>, bool) {
    match ty {
        FieldType::Bool => ("bool", Vec::new(), true),
        FieldType::Enum { variants } => ("enum", variants.clone(), true),
        FieldType::I32
        | FieldType::I64
        | FieldType::U32
        | FieldType::U64
        | FieldType::F32
        | FieldType::F64
        | FieldType::String => ("text", Vec::new(), true),
        FieldType::Vec2 => ("vec2", Vec::new(), true),
        FieldType::Vec3 => ("vec3", Vec::new(), true),
        FieldType::Vec4 => ("vec4", Vec::new(), true),
        FieldType::Quat => ("quat", Vec::new(), true),
        FieldType::Color => ("color", Vec::new(), true),
        FieldType::AssetRef { .. } => ("asset", Vec::new(), true),
        FieldType::EntityRef => ("node", Vec::new(), true),
        FieldType::Table { .. }
        | FieldType::Array { .. }
        | FieldType::Bytes
        | FieldType::Custom { .. } => ("none", Vec::new(), false),
    }
}

/// The descriptor key of the asset type an `AssetRef` field expects (e.g.
/// `"Texture"`), used by the reference picker to list only assets of that kind.
/// `None` for a bare `AssetRef` (no declared type) and for every non-asset
/// field type, in which case the picker falls back to all assets.
pub(crate) fn asset_type_for_field(ty: &FieldType) -> Option<String> {
    match ty {
        FieldType::AssetRef { asset_type } => asset_type
            .as_ref()
            .map(|asset_type| asset_type.key.as_str().to_string()),
        _ => None,
    }
}

/// Where a dragged node lands relative to a drop target in the hierarchy. The
/// editor shell maps a drag-drop gesture's zone onto one of these; `move_node`
/// turns it into a parent change plus a sibling re-ordering in a single command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropPosition {
    /// Insert as the target's previous sibling (same parent as the target).
    Before,
    /// Insert as the last child of the target.
    Inside,
    /// Insert as the target's next sibling (same parent as the target).
    After,
}

/// What kind of inspector section a group of rows belongs to. Drives whether
/// the section header offers remove/reset actions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SectionKind {
    /// The read-only Node block (Id/Parent/Order).
    #[default]
    Intrinsic,
    /// The Transform block.
    Transform,
    /// An engine component.
    Component,
    /// An attached C# script.
    Script,
}

/// A collapsible group of inspector rows (one component, the Transform block,
/// etc.). Computed per selected node and flattened to rows for the UI.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectorSection {
    /// Header label (component display name, "Transform", script key, ...).
    pub title: String,
    /// Routing key (component/script name); empty for intrinsic/Transform.
    pub component: String,
    /// Stable per-section fold key (selection-independent, per component-type).
    pub fold_key: String,
    pub kind: SectionKind,
    pub fields: Vec<InspectorField>,
    /// Any field in this section is overridden (prefab-instance rollup).
    pub is_modified: bool,
    /// The section can be removed (components) or detached (scripts).
    pub is_removable: bool,
    /// Script sections can be enabled/disabled independently of their field
    /// values. Non-script sections are always enabled.
    pub enabled: bool,
    /// Whether the section is currently collapsed in the UI.
    pub collapsed: bool,
}

/// Spatial dimension of an authoring node, mirroring the engine rule in
/// `acacia_node::load::node_dim`: a node is [`NodeDimension::D2`] iff it carries
/// a `transform_2d`, otherwise [`NodeDimension::D3`]. The engine's
/// `validate_dimensional_hierarchy` rejects any parent/child edge whose
/// dimensions differ, so the editor must keep every created/reparented edge
/// dimensionally consistent or the viewport's in-memory world reload fails with
/// `MixedDimensionHierarchy`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NodeDimension {
    /// 3D node: positioned by the `transform_3d` table.
    D3,
    /// 2D node: positioned by the `transform_2d` table.
    D2,
}

impl NodeDimension {
    /// Short human label used in console/diagnostic messages.
    pub fn label(self) -> &'static str {
        match self {
            Self::D3 => "3D",
            Self::D2 => "2D",
        }
    }

    /// The lowercase serialized `dimension` key written to the node file,
    /// matching `acacia_node::NodeDimension::as_serialized_key`.
    pub fn as_serialized_key(self) -> &'static str {
        match self {
            Self::D3 => "3d",
            Self::D2 => "2d",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SceneNode {
    pub id: String,
    pub name: String,
    pub active: bool,
    pub parent_id: Option<String>,
    pub order: i32,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub transform_2d: Option<Transform2DData>,
    pub components: toml::Table,
    pub scripts: toml::Table,
    pub instance: Option<String>,
    pub overrides: Option<toml::Table>,
    pub inspector_fields: Vec<InspectorField>,
}

impl SceneNode {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        let mut node = Self {
            id: id.into(),
            name: name.into(),
            active: true,
            parent_id: None,
            order: 0,
            position: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            instance: None,
            overrides: None,
            inspector_fields: Vec::new(),
        };
        node.refresh_inspector_fields();
        node
    }

    pub fn from_node_data(node: NodeData) -> Self {
        let active = editor_metadata_bool(&node.components, "active").unwrap_or(true);
        // A general or 2D node has no 3D transform table; the editor keeps the
        // 3D position/rotation/scale at identity for those (they are unused).
        let transform_3d = node.transform_3d.unwrap_or_default();
        let mut scene_node = Self {
            id: node.id.to_string(),
            name: node.name,
            active,
            parent_id: node.parent.map(|value| value.to_string()),
            order: node.order,
            position: transform_3d.position,
            rotation: transform_3d.rotation,
            scale: transform_3d.scale,
            transform_2d: node.transform_2d,
            components: node.components,
            scripts: node.scripts,
            instance: node.instance,
            overrides: node.overrides,
            inspector_fields: Vec::new(),
        };
        scene_node.refresh_inspector_fields();
        scene_node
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
    pub fn with_transform_2d(mut self, transform_2d: Transform2DData) -> Self {
        self.transform_2d = Some(transform_2d);
        self.refresh_inspector_fields();
        self
    }

    /// Spatial dimension per the engine rule: [`NodeDimension::D2`] iff a
    /// `transform_2d` is present, else [`NodeDimension::D3`].
    pub fn dimension(&self) -> NodeDimension {
        if self.transform_2d.is_some() {
            NodeDimension::D2
        } else {
            NodeDimension::D3
        }
    }

    pub fn to_node_data(&self) -> Result<NodeData, EditorStateError> {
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

        // The editor currently authors only 2D and 3D nodes; dimension follows
        // `transform_2d` presence. Emit exactly one transform table to match: a
        // 3D node carries `transform_3d`, a 2D node carries `transform_2d` only.
        let dimension = self.dimension();
        let transform_3d = match dimension {
            NodeDimension::D2 => None,
            _ => Some(Transform3DData {
                position: self.position,
                rotation: self.rotation,
                scale: self.scale,
            }),
        };
        Ok(NodeData {
            id,
            name: self.name.clone(),
            order: self.order,
            parent,
            dimension: Some(dimension.as_serialized_key().to_string()),
            transform_3d,
            transform_2d: self.transform_2d.clone(),
            components: self.components.clone(),
            scripts: self.scripts.clone(),
            instance: self.instance.clone(),
            overrides: self.overrides.clone(),
        })
    }

    fn refresh_inspector_fields(&mut self) {
        let parent = self.parent_id.clone().unwrap_or_else(|| "root".to_string());
        self.inspector_fields = vec![
            InspectorField::new("Node", "Id", self.id.clone()),
            InspectorField::new("Node", "Parent", parent),
            InspectorField::new("Node", "Order", self.order.to_string()),
            InspectorField::new("Transform", "Position", format_vec3(self.position))
                .editable_with_key("position"),
            InspectorField::new("Transform", "Rotation", format_quat(self.rotation))
                .editable_with_key("rotation"),
            InspectorField::new("Transform", "Scale", format_vec3(self.scale))
                .editable_with_key("scale"),
        ];
    }

    fn label_for_status(&self) -> String {
        if self.name.is_empty() {
            format!("node {}", self.id)
        } else {
            self.name.clone()
        }
    }

    pub fn script_enabled(&self, script_name: &str) -> bool {
        self.scripts
            .get(script_name)
            .and_then(toml::Value::as_table)
            .map(script_table_enabled)
            .unwrap_or(true)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AssetLifecycleState {
    Registered,
    Imported,
    ImportStale,
    SourceMissing,
}

impl AssetLifecycleState {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Registered => "Registered",
            Self::Imported => "Imported",
            Self::ImportStale => "Import Stale",
            Self::SourceMissing => "Source Missing",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetEntry {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub path: String,
    pub labels: Vec<String>,
    pub lifecycle_state: AssetLifecycleState,
    pub inspector_fields: Vec<InspectorField>,
    /// Stored import fingerprint for the active profile (`""` when the asset is
    /// unmanaged). Used by the shell as half of the thumbnail cache key so a
    /// reimport invalidates the cached preview.
    pub import_fingerprint: String,
    /// For a `.acaciadata` data asset, the data type's short name read from the
    /// file's `type` header (e.g. `WeaponStatsData`) — the ScriptableObject-style
    /// class the asset instances. `None` for every other asset, and for material
    /// `.acaciadata` files (whose type is the material shader, surfaced elsewhere).
    /// The shell shows it prominently in the inspector header so a data asset reads
    /// as its concrete type rather than the generic `Data` kind.
    pub data_type_name: Option<String>,
}

impl AssetEntry {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        kind: impl Into<String>,
        path: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind: kind.into(),
            path: path.into(),
            labels: Vec::new(),
            lifecycle_state: AssetLifecycleState::Registered,
            inspector_fields: Vec::new(),
            import_fingerprint: String::new(),
            data_type_name: None,
        }
    }

    pub fn with_import_fingerprint(mut self, fingerprint: impl Into<String>) -> Self {
        self.import_fingerprint = fingerprint.into();
        self
    }

    pub fn with_data_type_name(mut self, type_name: impl Into<String>) -> Self {
        self.data_type_name = Some(type_name.into());
        self
    }

    pub fn with_labels(mut self, labels: Vec<String>) -> Self {
        self.labels = normalized_labels(labels);
        self
    }

    pub fn with_lifecycle_state(mut self, state: AssetLifecycleState) -> Self {
        self.lifecycle_state = state;
        self
    }

    pub fn with_inspector_fields(mut self, fields: Vec<InspectorField>) -> Self {
        self.inspector_fields = fields;
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConsoleEntry {
    pub level: ConsoleLevel,
    pub message: String,
    pub source: String,
}

impl ConsoleEntry {
    pub fn info(message: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            level: ConsoleLevel::Info,
            message: message.into(),
            source: source.into(),
        }
    }

    pub fn warn(message: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            level: ConsoleLevel::Warn,
            message: message.into(),
            source: source.into(),
        }
    }

    pub fn error(message: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            level: ConsoleLevel::Error,
            message: message.into(),
            source: source.into(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptBehaviorEntry {
    pub full_name: String,
    pub simple_name: String,
    pub type_id: u64,
    pub callback_mask: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditorPanelSnapshot {
    pub project_name: String,
    pub project_path: String,
    pub scene_nodes: Vec<SceneNode>,
    pub inspector_fields: Vec<InspectorField>,
    pub assets: Vec<AssetEntry>,
    pub component_descriptors: Vec<ComponentDescriptor>,
    pub script_behaviors: Vec<ScriptBehaviorEntry>,
    pub script_behavior_discovery_error: Option<String>,
    /// Short names of the harvested data-asset types, in manifest order. Drives the
    /// shell's "New Data Asset" type picker; empty when no schema has been built.
    pub data_asset_types: Vec<String>,
    pub console_entries: Vec<ConsoleEntry>,
    pub selected_node_id: String,
    /// The full multi-selection set (includes the active `selected_node_id`).
    pub selected_node_ids: Vec<String>,
    pub selected_node_name: String,
    pub selected_node_position: String,
    pub selected_node_rotation: String,
    pub selected_node_scale: String,
    pub selected_asset_id: String,
    /// The object currently displayed by the Inspector. When the Inspector is
    /// unlocked this mirrors the active selection; when locked it stays on the
    /// locked node/asset while the editor selection can move elsewhere.
    pub inspector_target_id: String,
    /// `"node"`, `"asset"`, or `"none"` for the Inspector target.
    pub inspector_target_type: String,
    /// Number of nodes represented by the Inspector target. This is the active
    /// multi-selection count while unlocked, and 1 for a locked node.
    pub inspector_selection_count: usize,
    pub inspector_locked: bool,
    pub inspector_debug: bool,
    /// Folder the asset browser is currently scoped to (`""` = assets root).
    pub asset_browser_folder: String,
    pub active_tool: EditorTool,
    pub viewport_status: String,
    pub dirty_state: EditorDirtyState,
    pub is_world_dirty: bool,
    pub is_asset_registry_dirty: bool,
    pub is_project_settings_dirty: bool,
    pub are_scripts_dirty: bool,
    pub is_project_dirty: bool,
    pub can_save_world: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub undo_label: String,
    pub redo_label: String,
    /// Per-expanded-node prefab baseline component tables, keyed by expanded node
    /// id. Lets consumers (e.g. the headless inspector route) compute per-property
    /// override status. Empty for nodes that are not prefab-instance members.
    pub instance_baselines: HashMap<String, toml::Table>,
    /// The selected node's inspector rows grouped into collapsible sections.
    pub inspector_sections: Vec<InspectorSection>,
    /// Whether the selected node is part of a prefab instance.
    pub selected_is_prefab_instance: bool,
    /// The prefab source path when the selected node is a prefab-instance member.
    pub selected_prefab_path: Option<String>,
    /// Background editor jobs (imports, builds, saves) for the Tasks panel. Empty
    /// in [`EditorState::snapshot`] (the state owns no job queue);
    /// [`crate::service::EditorService::snapshot`] overrides it with the live
    /// queue so the Jobs refresh hint can feed the panel from the snapshot.
    pub jobs: Vec<crate::service::EditorJobSnapshot>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EditorDirtyState {
    pub scene: bool,
    pub asset_registry: bool,
    pub project_settings: bool,
    pub scripts: bool,
}

impl EditorDirtyState {
    pub fn any(&self) -> bool {
        self.scene || self.asset_registry || self.project_settings || self.scripts
    }
}

/// Provenance for one expanded prefab-instance node, keyed by the expanded
/// node id. Used by the inspector to compute per-field override status and by
/// the override-edit path to route deltas back onto the authored instance root.
#[derive(Clone, Debug, PartialEq)]
struct ExpansionMeta {
    /// Authored instance-root node id that owns this expanded node.
    instance_root_id: String,
    /// `"self"` for the instance root, else the prefab-internal node UUID string.
    prefab_node_key: String,
    /// The prefab's authored component table for this node (pre-merge baseline).
    prefab_baseline_components: toml::Table,
    /// The prefab source path the instance references.
    prefab_path: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditorState {
    project_name: String,
    project_path: String,
    scene_document: Option<SceneDocumentMetadata>,
    /// Authored world nodes. Prefab instances are stored as a single node
    /// carrying `instance` + `overrides`; their descendants live in the prefab.
    /// This is the list that is saved and snapshotted for undo.
    scene_nodes: Vec<SceneNode>,
    /// Derived view with prefab instances expanded (root + descendants merged
    /// with overrides). Rebuilt from `scene_nodes` on every mutation. The
    /// inspector and hierarchy read this; identical to `scene_nodes` when no
    /// instances are present.
    expanded_nodes: Vec<SceneNode>,
    /// Per-expanded-node override provenance, keyed by expanded node id.
    expansion: HashMap<String, ExpansionMeta>,
    /// Cache of resolved prefab `NodeFile`s, keyed by their `instance` path.
    prefab_sources: HashMap<String, NodeFile>,
    saved_scene_nodes: Vec<SceneNode>,
    assets: Vec<AssetEntry>,
    saved_assets: Vec<AssetEntry>,
    script_behaviors: Vec<ScriptBehaviorEntry>,
    script_behavior_discovery_error: Option<String>,
    project_settings_dirty: bool,
    scripts_dirty: bool,
    console_entries: Vec<ConsoleEntry>,
    selected_node_id: String,
    /// The full multi-selection set (the active `selected_node_id` is its
    /// primary). Collapses to the active on any single-selection change.
    selected_node_ids: Vec<String>,
    selected_asset_id: String,
    inspector_locked_target: Option<SelectionState>,
    /// When set, the Inspector targets the project's settings (schema-driven rows
    /// from [`Self::settings_categories`]) instead of a node or asset. This is a
    /// separate target *mode*: it survives a refresh (it is plain editor state,
    /// not rebuilt from the scene/asset set) and is cleared the moment a concrete
    /// node or asset selection is applied, restoring the normal inspector.
    project_settings_target: bool,
    /// Settings schemas injected by the shell at construction, one per registered
    /// settings provider. editor-core renders one inspector section per category
    /// when the project-settings target is active. Empty by default.
    settings_categories: Vec<crate::settings_fields::SettingsCategory>,
    inspector_debug: bool,
    asset_browser_folder: String,
    active_tool: EditorTool,
    viewport_status: String,
    history: CommandHistory,
    component_manifest: Option<DescriptorManifest>,
    /// Short names of the data-asset types harvested by the last script build, in
    /// manifest order. Cached so the snapshot can expose the "New Data Asset" type
    /// list without re-reading `data_manifest.json` on every snapshot; refreshed
    /// alongside the asset registry (project open and after a script build).
    data_asset_type_names: Vec<String>,
    /// Collapsed inspector sections, keyed by section fold key (per
    /// component-type, so the fold state is sticky across node selection). Pure
    /// UI state: never part of the undo history or the saved world.
    collapsed_sections: HashSet<String>,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            project_name: "No Project".to_string(),
            project_path: String::new(),
            scene_document: None,
            scene_nodes: Vec::new(),
            expanded_nodes: Vec::new(),
            expansion: HashMap::new(),
            prefab_sources: HashMap::new(),
            saved_scene_nodes: Vec::new(),
            assets: Vec::new(),
            saved_assets: Vec::new(),
            script_behaviors: Vec::new(),
            script_behavior_discovery_error: None,
            project_settings_dirty: false,
            scripts_dirty: false,
            console_entries: Vec::new(),
            selected_node_id: String::new(),
            selected_node_ids: Vec::new(),
            selected_asset_id: String::new(),
            inspector_locked_target: None,
            project_settings_target: false,
            settings_categories: Vec::new(),
            inspector_debug: false,
            asset_browser_folder: String::new(),
            active_tool: EditorTool::Select,
            viewport_status: "No world loaded.".to_string(),
            history: CommandHistory::default(),
            component_manifest: None,
            data_asset_type_names: Vec::new(),
            collapsed_sections: HashSet::new(),
        }
    }
}

impl EditorState {
    pub fn set_project(
        &mut self,
        name: impl Into<String>,
        path: impl Into<String>,
        viewport_status: impl Into<String>,
    ) {
        self.project_name = name.into();
        self.project_path = path.into();
        self.viewport_status = viewport_status.into();
        self.selected_node_id.clear();
        self.selected_asset_id.clear();
        self.asset_browser_folder.clear();
        self.scene_document = None;
        self.scene_nodes.clear();
        self.expanded_nodes.clear();
        self.expansion.clear();
        self.prefab_sources.clear();
        self.saved_scene_nodes.clear();
        self.assets.clear();
        self.saved_assets.clear();
        self.script_behaviors.clear();
        self.script_behavior_discovery_error = None;
        self.project_settings_dirty = false;
        self.scripts_dirty = false;
        self.history.clear();
        self.collapsed_sections.clear();
        self.console_entries
            .push(ConsoleEntry::info("Project state refreshed.", "editor"));
    }

    pub fn set_scene_document(&mut self, relative_path: impl Into<String>, header: &NodeHeader) {
        self.scene_document = Some(SceneDocumentMetadata {
            relative_path: relative_path.into(),
            id: header.id,
            name: header.name.clone(),
            format_version: header.format_version,
            settings: header.settings.clone(),
        });
        self.history.clear();
    }

    pub fn set_scene_nodes(&mut self, nodes: Vec<SceneNode>) {
        self.scene_nodes = nodes;
        self.saved_scene_nodes = self.scene_nodes.clone();
        self.history.clear();
        self.rebuild_expanded();
        if !self.selected_node_id.is_empty()
            && !self
                .expanded_nodes
                .iter()
                .any(|node| node.id == self.selected_node_id)
        {
            self.selected_node_id.clear();
        }
        self.clear_stale_inspector_lock();
    }

    /// Replace the active world document with a freshly-built empty world (a
    /// single `Root` node), in memory. Nothing is written until the world is
    /// saved, so this is the editor's "New World".
    pub fn new_scene(&mut self, relative_path: impl Into<String>) {
        let relative_path = relative_path.into();
        let header = NodeHeader {
            id: Uuid::new_v4(),
            name: scene_name_from_path(&relative_path),
            format_version: 2,
            settings: NodeSettings::default(),
        };
        let root = NodeData {
            id: Uuid::new_v4(),
            name: "Root".to_string(),
            order: 0,
            parent: None,
            dimension: Some(NodeDimension::D3.as_serialized_key().to_string()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            instance: None,
            overrides: None,
        };
        self.set_scene_document(relative_path, &header);
        self.set_scene_nodes(vec![SceneNode::from_node_data(root)]);
        self.selected_node_id.clear();
        self.selected_node_ids.clear();
        self.inspector_locked_target = None;
    }

    /// Replace the active scene document with one loaded from disk (Open Scene /
    /// switch active scene). Clears the selection and undo history.
    pub fn load_scene_document(&mut self, relative_path: impl Into<String>, node_file: NodeFile) {
        self.set_scene_document(relative_path, &node_file.header);
        self.set_scene_nodes(
            node_file
                .nodes
                .into_iter()
                .map(SceneNode::from_node_data)
                .collect(),
        );
        self.selected_node_id.clear();
        self.selected_node_ids.clear();
        self.inspector_locked_target = None;
    }

    /// Point the active scene document at a new project-relative path (Save As).
    /// Keeps the in-memory nodes; the next save writes them to the new path.
    pub fn set_scene_document_path(
        &mut self,
        relative_path: impl Into<String>,
    ) -> Result<(), EditorStateError> {
        let relative_path = relative_path.into();
        match &mut self.scene_document {
            Some(document) => {
                document.name = scene_name_from_path(&relative_path);
                document.relative_path = relative_path;
                Ok(())
            }
            None => Err(EditorStateError::NoSceneDocument),
        }
    }

    pub fn close_world_document(&mut self) {
        self.scene_document = None;
        self.scene_nodes.clear();
        self.expanded_nodes.clear();
        self.expansion.clear();
        self.prefab_sources.clear();
        self.saved_scene_nodes.clear();
        self.selected_node_id.clear();
        self.selected_node_ids.clear();
        self.history.clear();
        self.viewport_status = "No world document loaded.".to_string();
    }

    pub fn set_component_manifest(&mut self, manifest: DescriptorManifest) {
        self.component_manifest = Some(manifest);
    }

    /// Replace the cached harvested data-asset type names (manifest order). Set by
    /// the project layer whenever it reloads the asset registry, so the snapshot's
    /// "New Data Asset" type list stays in step with the built schema.
    pub fn set_data_asset_type_names(&mut self, names: Vec<String>) {
        self.data_asset_type_names = names;
    }

    pub fn set_script_behavior_manifest(
        &mut self,
        behaviors: Vec<ScriptBehaviorEntry>,
        discovery_error: Option<String>,
    ) {
        self.script_behaviors = behaviors;
        self.script_behavior_discovery_error = discovery_error;
    }

    pub fn component_manifest(&self) -> Option<&DescriptorManifest> {
        self.component_manifest.as_ref()
    }

    pub fn project_path(&self) -> &str {
        &self.project_path
    }

    pub fn scene_document_path(&self) -> Option<&str> {
        self.scene_document
            .as_ref()
            .map(|document| document.relative_path.as_str())
    }

    pub fn world_document_name(&self) -> Option<&str> {
        self.scene_document
            .as_ref()
            .map(|document| document.name.as_str())
    }

    /// Build a standalone [`NodeFile`] from the subtree rooted at `node_id` (the
    /// node plus all its descendants), re-rooted so the root's parent is cleared.
    /// This is the prefab body: a single-root reusable node asset capturing the
    /// selected object and everything under it. Authoring-only — components and
    /// scripts are carried verbatim; descendant parent links stay within the
    /// subtree. The header gets a fresh id and `name`.
    pub fn subtree_node_file(
        &self,
        node_id: &str,
        name: &str,
    ) -> Result<NodeFile, EditorStateError> {
        if !self.scene_nodes.iter().any(|node| node.id == node_id) {
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        }
        // Collect the subtree ids breadth-first over the flat parent_id graph.
        let mut ids = vec![node_id.to_string()];
        let mut cursor = 0;
        while cursor < ids.len() {
            let parent = ids[cursor].clone();
            for node in &self.scene_nodes {
                if node.parent_id.as_deref() == Some(parent.as_str())
                    && !ids.iter().any(|id| id == &node.id)
                {
                    ids.push(node.id.clone());
                }
            }
            cursor += 1;
        }

        let mut nodes = Vec::with_capacity(ids.len());
        for node in &self.scene_nodes {
            if !ids.iter().any(|id| id == &node.id) {
                continue;
            }
            let mut data = node.to_node_data()?;
            // The chosen root becomes the prefab's single root.
            if node.id == node_id {
                data.parent = None;
            }
            nodes.push(data);
        }

        Ok(NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: name.to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes,
        })
    }

    pub fn to_node_file(&self) -> Result<NodeFile, EditorStateError> {
        let Some(document) = &self.scene_document else {
            return Err(EditorStateError::NoSceneDocument);
        };
        self.validate_scene_graph()?;

        Ok(NodeFile {
            header: NodeHeader {
                id: document.id,
                name: document.name.clone(),
                format_version: document.format_version,
                settings: document.settings.clone(),
            },
            nodes: self
                .scene_nodes
                .iter()
                .map(SceneNode::to_node_data)
                .collect::<Result<Vec<_>, _>>()?,
        })
    }

    pub fn set_assets(&mut self, assets: Vec<AssetEntry>) {
        self.assets = assets;
        self.saved_assets = self.assets.clone();
        self.history.clear();
        self.clear_stale_asset_selection();
        self.clear_stale_asset_browser_folder();
        self.clear_stale_inspector_lock();
    }

    pub fn set_assets_dirty(&mut self, assets: Vec<AssetEntry>) {
        self.replace_assets_undoable("Update assets", assets);
    }

    pub fn replace_assets_undoable(&mut self, label: impl Into<String>, assets: Vec<AssetEntry>) {
        if self.assets == assets {
            return;
        }

        let mut after = self.current_asset_state();
        after.assets = assets;
        if !after.selection.asset_id.is_empty()
            && !after
                .assets
                .iter()
                .any(|asset| asset.id == after.selection.asset_id)
        {
            after.selection = SelectionState::empty();
            after.viewport_status = "Asset selection cleared.".to_string();
        }

        self.execute_command(EditorCommand::Assets {
            label: label.into(),
            before: self.current_asset_state(),
            after,
        });
    }

    /// Record a project-settings file edit in the command history so undo/redo
    /// reach the service's settings journal in order. The file bytes were already
    /// written by the caller; this only stamps `label` into the history (the
    /// command has no in-memory state to apply, so `execute_command`'s redo is a
    /// no-op).
    pub fn record_settings_edit(&mut self, label: impl Into<String>) {
        self.execute_command(EditorCommand::Settings {
            label: label.into(),
        });
    }

    pub fn mark_assets_saved(&mut self) {
        self.saved_assets = self.assets.clone();
    }

    pub fn mark_project_settings_dirty(&mut self) {
        self.project_settings_dirty = true;
    }

    pub fn mark_project_settings_saved(&mut self) {
        self.project_settings_dirty = false;
    }

    pub fn mark_scripts_dirty(&mut self) {
        self.scripts_dirty = true;
    }

    pub fn mark_scripts_saved(&mut self) {
        self.scripts_dirty = false;
    }

    fn clear_stale_asset_selection(&mut self) {
        if !self.selected_asset_id.is_empty()
            && !self
                .assets
                .iter()
                .any(|asset| asset.id == self.selected_asset_id)
        {
            self.selected_asset_id.clear();
            self.viewport_status = if self.selected_node_id.is_empty() {
                "Asset selection cleared.".to_string()
            } else {
                self.viewport_status.clone()
            };
        }
    }

    /// Scope the asset browser to `folder`. This is plain view-navigation state
    /// (not undoable): it only changes which folder/assets the panel displays.
    pub fn set_asset_browser_folder(&mut self, folder: &str) {
        self.asset_browser_folder = crate::asset_tree::normalize_folder_arg(folder);
    }

    /// Drop the current browser folder if it no longer exists after an asset
    /// set change, falling back to the root.
    fn clear_stale_asset_browser_folder(&mut self) {
        if self.asset_browser_folder.is_empty() {
            return;
        }
        if !crate::asset_tree::folder_exists(&self.assets, &self.asset_browser_folder) {
            self.asset_browser_folder.clear();
        }
    }

    pub fn select_node(&mut self, id: &str) {
        let Some(node) = self.expanded_nodes.iter().find(|node| node.id == id) else {
            self.console_entries.push(ConsoleEntry::warn(
                "Node selection no longer exists.",
                "editor",
            ));
            return;
        };

        let before = self.current_selection();
        let after = SelectionState::node(node.id.clone());
        if before == after && !self.project_settings_target {
            return;
        }

        self.execute_command(EditorCommand::Selection {
            label: format!("Select node {}", node.name),
            before,
            before_status: self.viewport_status.clone(),
            after,
            after_status: format!("Selected node: {}", node.name),
        });
    }

    /// Select multiple nodes at once. The first becomes the active node (drives
    /// the inspector + undo); the full set is tracked for multi-node operations
    /// and hierarchy highlighting. Unknown ids are dropped; an empty result
    /// clears the selection.
    pub fn select_nodes(&mut self, ids: &[String]) {
        let valid: Vec<String> = ids
            .iter()
            .filter(|id| self.expanded_nodes.iter().any(|node| &node.id == *id))
            .cloned()
            .collect();
        if valid.is_empty() {
            self.clear_selection();
            return;
        }
        // Make the first the active node (records undo + applies, which resets
        // the multi-set to just the active)...
        self.select_node(&valid[0]);
        // ...then widen the set to the full selection.
        self.selected_node_ids = valid;
    }

    /// The current multi-selection set (the active node is its primary).
    pub fn selected_node_ids(&self) -> &[String] {
        &self.selected_node_ids
    }

    pub fn set_inspector_locked(&mut self, locked: bool) {
        if !locked {
            self.inspector_locked_target = None;
            return;
        }
        let target = self.current_selection();
        if target == SelectionState::empty() {
            return;
        }
        self.inspector_locked_target = Some(target);
        self.clear_stale_inspector_lock();
    }

    pub fn inspector_locked(&self) -> bool {
        self.validated_inspector_lock().is_some()
    }

    pub fn set_inspector_debug(&mut self, debug: bool) {
        self.inspector_debug = debug;
    }

    pub fn inspector_debug(&self) -> bool {
        self.inspector_debug
    }

    pub fn select_asset(&mut self, id: &str) {
        let Some(asset) = self.assets.iter().find(|asset| asset.id == id) else {
            self.console_entries.push(ConsoleEntry::warn(
                "Asset selection no longer exists.",
                "editor",
            ));
            return;
        };

        let before = self.current_selection();
        let after = SelectionState::asset(asset.id.clone());
        if before == after && !self.project_settings_target {
            return;
        }

        self.execute_command(EditorCommand::Selection {
            label: format!("Select asset {}", asset.name),
            before,
            before_status: self.viewport_status.clone(),
            after,
            after_status: format!("Selected asset: {}", asset.name),
        });
    }

    /// Install the settings schemas the inspector renders when the
    /// project-settings target is active. Called once by the shell at
    /// construction; each category becomes one inspector section.
    pub fn set_settings_categories(
        &mut self,
        categories: Vec<crate::settings_fields::SettingsCategory>,
    ) {
        self.settings_categories = categories;
    }

    /// The injected settings categories (one per registered settings provider).
    pub fn settings_categories(&self) -> &[crate::settings_fields::SettingsCategory] {
        &self.settings_categories
    }

    /// Switch the Inspector to the project-settings target. This is a view-mode
    /// toggle (not undoable, like inspector lock): it clears any node/asset
    /// selection so the inspector shows the schema-driven settings sections, and
    /// survives a refresh until a concrete node/asset is selected.
    pub fn select_project_settings(&mut self) {
        self.project_settings_target = true;
        self.selected_node_id.clear();
        self.selected_node_ids.clear();
        self.selected_asset_id.clear();
        self.inspector_locked_target = None;
        self.viewport_status = "Selected project settings.".to_string();
        self.console_entries
            .push(ConsoleEntry::info("Selected project settings.", "editor"));
    }

    /// Whether the Inspector is currently targeting the project settings.
    pub fn project_settings_target(&self) -> bool {
        self.project_settings_target
    }

    pub fn clear_selection(&mut self) {
        let before = self.current_selection();
        if before == SelectionState::empty() {
            return;
        }

        self.execute_command(EditorCommand::Selection {
            label: "Clear selection".to_string(),
            before,
            before_status: self.viewport_status.clone(),
            after: SelectionState::empty(),
            after_status: "Selection cleared.".to_string(),
        });
    }

    pub fn activate_tool(&mut self, id: &str) {
        let Some(tool) = EditorTool::from_id(id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Unknown editor tool {id}"),
                "toolbar",
            ));
            return;
        };

        if self.active_tool == tool {
            return;
        }

        self.execute_command(EditorCommand::Tool {
            before: self.active_tool.clone(),
            after: tool.clone(),
            label: format!("Set tool {}", tool.label()),
        });
    }

    pub fn clear_console(&mut self) {
        self.console_entries.clear();
    }

    /// Append a console entry. Used to surface play-session logs to the editor
    /// console so an agent observes runtime output alongside editor messages.
    pub fn push_console_entry(&mut self, entry: ConsoleEntry) {
        self.console_entries.push(entry);
        // Bound the console so a long session (or a chatty engine log stream
        // forwarded here) cannot grow it without limit; keep the most recent.
        // Trim down to a lower watermark when the cap is hit so the O(n) front
        // drain runs once per batch rather than on every push past the cap.
        const MAX_CONSOLE_ENTRIES: usize = 2000;
        const CONSOLE_TRIM_TO: usize = 1800;
        if self.console_entries.len() > MAX_CONSOLE_ENTRIES {
            let excess = self.console_entries.len() - CONSOLE_TRIM_TO;
            self.console_entries.drain(0..excess);
        }
    }

    pub fn create_scene_node(&mut self) {
        let _ = self.create_scene_node_with_options(None, None, None);
    }

    pub fn create_scene_node_with_options(
        &mut self,
        name: Option<&str>,
        parent_id: Option<&str>,
        transform: Option<([f32; 3], [f32; 4], [f32; 3])>,
    ) -> Result<String, EditorStateError> {
        if self.scene_document.is_none() {
            self.console_entries.push(ConsoleEntry::warn(
                "Open a world before creating nodes.",
                "world nodes",
            ));
            return Err(EditorStateError::NoSceneDocument);
        }

        let mut after_nodes = self.scene_nodes.clone();
        let parent_id = match parent_id {
            Some(parent_id) if !parent_id.is_empty() => {
                if !self.scene_nodes.iter().any(|node| node.id == parent_id) {
                    self.console_entries.push(ConsoleEntry::warn(
                        format!("Parent node '{parent_id}' no longer exists."),
                        "world nodes",
                    ));
                    return Err(EditorStateError::InvalidParentNodeId(parent_id.to_string()));
                }
                Some(parent_id.to_string())
            }
            Some(_) => None,
            None => match self.parent_for_new_node() {
                Ok(parent_id) => parent_id,
                Err(err) => {
                    self.console_entries
                        .push(ConsoleEntry::warn(err.to_string(), "world nodes"));
                    return Err(err);
                }
            },
        };
        let order = self.next_sibling_order(parent_id.as_deref());
        let node_id = Uuid::new_v4().to_string();
        let node_name = name
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.next_node_name("Node"));
        validate_scene_node_name(&node_id, &node_name)?;
        let (position, rotation, scale) =
            transform.unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0]));
        // Inherit the parent's dimension so the new edge stays dimensionally
        // consistent (the engine rejects a 2D child under a 3D parent and vice
        // versa). A top-level node (no parent) keeps the historical 3D default
        // so existing callers and tests are unaffected. Under a 2D parent the
        // node becomes 2D, mapping the optional 3D transform argument onto the
        // `transform_2d` table so explicit transforms from host/live-control
        // still land.
        let parent_dim = parent_id
            .as_deref()
            .map(|id| self.node_dimension_for_id(id));
        let node = SceneNode::new(node_id.clone(), node_name.clone())
            .with_parent_id(parent_id)
            .with_order(order)
            .with_transform(position, rotation, scale);
        let node = if parent_dim == Some(NodeDimension::D2) {
            node.with_transform_2d(transform_2d_from_transform_3d(position, rotation, scale))
        } else {
            node
        };
        validate_scene_node_transform(&node)?;
        after_nodes.push(node);

        let mut after = self.current_scene_state();
        after.nodes = after_nodes;
        after.selection = SelectionState::node(node_id);
        after.viewport_status = format!("Created node: {node_name}");

        self.execute_command(EditorCommand::Scene {
            label: format!("Create node {node_name}"),
            before: self.current_scene_state(),
            after,
        });
        Ok(self.selected_node_id.clone())
    }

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
    pub fn create_scene_node_with_preset(
        &mut self,
        base_name: &str,
        components: &[&str],
        dimension: NodeDimension,
    ) -> Result<String, EditorStateError> {
        if self.scene_document.is_none() {
            self.console_entries.push(ConsoleEntry::warn(
                "Open a world before creating nodes.",
                "world nodes",
            ));
            return Err(EditorStateError::NoSceneDocument);
        }

        // Resolve every preset component before mutating anything so an unknown
        // name aborts without a partial node.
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
        // The new node's dimension is fixed by its preset, so it cannot inherit
        // the parent's. If the selected parent has a different dimension, create
        // the node at top level instead of producing an invalid mixed-dimension
        // edge that would break the viewport reload. Multiple roots of different
        // dimensions are legal.
        if let Some(selected_parent) = parent_id.as_deref() {
            let parent_dim = self.node_dimension_for_id(selected_parent);
            if parent_dim != dimension {
                self.console_entries.push(ConsoleEntry::info(
                    format!(
                        "Created {} {base_name} at top level: the selected {} node cannot parent it.",
                        dimension.label(),
                        parent_dim.label()
                    ),
                    "world nodes",
                ));
                parent_id = None;
            }
        }
        let order = self.next_sibling_order(parent_id.as_deref());
        let node_id = Uuid::new_v4().to_string();
        let node_name = self.next_node_name(base_name);
        validate_scene_node_name(&node_id, &node_name)?;

        let mut node = SceneNode::new(node_id.clone(), node_name.clone())
            .with_parent_id(parent_id)
            .with_order(order)
            .with_transform([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0]);
        // A 2D preset must carry an identity `transform_2d` so the engine treats
        // it as a 2D node; the `transform_3d` fields stay at identity and are
        // ignored for a 2D node by the in-memory viewport reload.
        if dimension == NodeDimension::D2 {
            node = node.with_transform_2d(Transform2DData::default());
        }
        validate_scene_node_transform(&node)?;
        for descriptor in &descriptors {
            node.components.insert(
                descriptor.name.clone(),
                toml::Value::Table(component_default_table(descriptor)),
            );
        }
        node.refresh_inspector_fields();

        let mut after_nodes = self.scene_nodes.clone();
        after_nodes.push(node);

        let mut after = self.current_scene_state();
        after.nodes = after_nodes;
        after.selection = SelectionState::node(node_id);
        after.viewport_status = format!("Created node: {node_name}");

        self.execute_command(EditorCommand::Scene {
            label: format!("Create {node_name}"),
            before: self.current_scene_state(),
            after,
        });
        Ok(self.selected_node_id.clone())
    }

    pub fn duplicate_selected_node(&mut self) {
        let Some(source) = self
            .scene_nodes
            .iter()
            .find(|node| node.id == self.selected_node_id)
            .cloned()
        else {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before duplicating.",
                "world nodes",
            ));
            return;
        };

        let subtree_ids = self.descendant_ids(&source.id);
        let subtree_nodes = self
            .scene_nodes
            .iter()
            .filter(|node| subtree_ids.iter().any(|id| id == &node.id))
            .cloned()
            .collect::<Vec<_>>();
        let id_map = subtree_nodes
            .iter()
            .map(|node| (node.id.clone(), Uuid::new_v4().to_string()))
            .collect::<HashMap<_, _>>();
        let duplicate_parent_id = if source.parent_id.is_none() {
            Some(source.id.clone())
        } else {
            source.parent_id.clone()
        };

        let mut after = self.current_scene_state();
        let mut duplicate_root_id = String::new();
        let mut duplicate_root_name = String::new();
        for source_node in subtree_nodes {
            let mut duplicate = source_node.clone();
            duplicate.id = id_map
                .get(&source_node.id)
                .cloned()
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            if source_node.id == source.id {
                duplicate.name = self.next_duplicate_node_name(&source.name);
                duplicate.parent_id = duplicate_parent_id.clone();
                duplicate.order = self.next_sibling_order(duplicate.parent_id.as_deref());
                duplicate_root_id = duplicate.id.clone();
                duplicate_root_name = duplicate.name.clone();
            } else {
                duplicate.parent_id = source_node
                    .parent_id
                    .as_ref()
                    .and_then(|parent_id| id_map.get(parent_id).cloned());
            }
            duplicate.refresh_inspector_fields();
            after.nodes.push(duplicate);
        }
        after.selection = SelectionState::node(duplicate_root_id);
        after.viewport_status = format!("Duplicated node: {duplicate_root_name}");

        self.execute_command(EditorCommand::Scene {
            label: format!("Duplicate node {}", source.name),
            before: self.current_scene_state(),
            after,
        });
    }

    pub fn delete_selected_node(&mut self) {
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before deleting.",
                "world nodes",
            ));
            return;
        }

        let Some(node) = self
            .scene_nodes
            .iter()
            .find(|node| node.id == self.selected_node_id)
            .cloned()
        else {
            self.console_entries.push(ConsoleEntry::warn(
                "Selected node no longer exists.",
                "world nodes",
            ));
            return;
        };

        if node.parent_id.is_none() && self.root_node_ids().len() == 1 {
            self.console_entries.push(ConsoleEntry::warn(
                "Root node cannot be deleted.",
                "world nodes",
            ));
            return;
        }

        let deleted_ids = self.descendant_ids(&node.id);
        let after_nodes = self
            .scene_nodes
            .iter()
            .filter(|candidate| !deleted_ids.iter().any(|id| id == &candidate.id))
            .cloned()
            .collect::<Vec<_>>();

        let mut after = self.current_scene_state();
        after.nodes = after_nodes;
        after.selection = SelectionState::empty();
        after.viewport_status = format!("Deleted node: {}", node.name);

        self.execute_command(EditorCommand::Scene {
            label: format!("Delete node {}", node.name),
            before: self.current_scene_state(),
            after,
        });
    }

    /// Delete every node in `ids` (and each of their subtrees) in one undoable
    /// command. Unknown ids are skipped, duplicates collapse, and overlapping
    /// selections (a node and one of its ancestors) delete once. The single-root
    /// invariant is upheld: a request that would remove every root is refused as
    /// a no-op with a console warning, mirroring [`delete_selected_node`].
    pub fn delete_nodes(&mut self, ids: &[&str]) -> Result<(), EditorStateError> {
        let mut targets: Vec<String> = Vec::new();
        for id in ids {
            if self.scene_nodes.iter().any(|node| node.id == *id)
                && !targets.iter().any(|existing| existing == *id)
            {
                targets.push((*id).to_string());
            }
        }
        if targets.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before deleting.",
                "world nodes",
            ));
            return Ok(());
        }

        let mut deleted_ids: HashSet<String> = HashSet::new();
        for id in &targets {
            for descendant in self.descendant_ids(id) {
                deleted_ids.insert(descendant);
            }
        }

        let after_nodes = self
            .scene_nodes
            .iter()
            .filter(|node| !deleted_ids.contains(&node.id))
            .cloned()
            .collect::<Vec<_>>();

        let had_root = self.scene_nodes.iter().any(|node| node.parent_id.is_none());
        let keeps_root = after_nodes.iter().any(|node| node.parent_id.is_none());
        if had_root && !keeps_root {
            self.console_entries.push(ConsoleEntry::warn(
                "Cannot delete every root node.",
                "world nodes",
            ));
            return Ok(());
        }

        let (label, status) = if targets.len() == 1 {
            let name = self
                .scene_nodes
                .iter()
                .find(|node| node.id == targets[0])
                .map(|node| node.name.clone())
                .unwrap_or_default();
            (
                format!("Delete node {name}"),
                format!("Deleted node: {name}"),
            )
        } else {
            let count = targets.len();
            (
                format!("Delete {count} nodes"),
                format!("Deleted {count} nodes"),
            )
        };

        let mut after = self.current_scene_state();
        after.nodes = after_nodes;
        after.selection = SelectionState::empty();
        after.viewport_status = status;

        self.execute_command(EditorCommand::Scene {
            label,
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    /// Move `source_id` to sit before, inside, or after `target_id` in one
    /// undoable command. `Before`/`After` reparent the source to the target's
    /// parent and slot it next to the target; `Inside` makes it the target's
    /// last child. The destination parent's children `order` values are re-packed
    /// contiguously so the slot is exact; the source's former siblings keep their
    /// orders (which may leave a gap, harmless since order is only a sort key).
    /// Structural illegalities (cycles, or a move that would create a second root)
    /// are caught by [`validate_scene_node_graph`] and returned as errors without
    /// mutating, matching [`reparent_node`].
    pub fn move_node(
        &mut self,
        source_id: &str,
        target_id: &str,
        position: DropPosition,
    ) -> Result<(), EditorStateError> {
        let Some(source_index) = self
            .scene_nodes
            .iter()
            .position(|node| node.id == source_id)
        else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{source_id}' no longer exists."),
                "world nodes",
            ));
            return Err(EditorStateError::InvalidNodeId(source_id.to_string()));
        };
        let Some(target) = self.scene_nodes.iter().find(|node| node.id == target_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{target_id}' no longer exists."),
                "world nodes",
            ));
            return Err(EditorStateError::InvalidNodeId(target_id.to_string()));
        };
        if source_id == target_id {
            return Ok(());
        }

        let new_parent: Option<String> = match position {
            DropPosition::Inside => Some(target_id.to_string()),
            DropPosition::Before | DropPosition::After => target.parent_id.clone(),
        };

        // Reject a dimension mismatch before mutating, mirroring `reparent_node`:
        // the hierarchy drag-drop path reaches here directly and would otherwise
        // bypass that guard, letting a 2D node land under a 3D parent (or vice
        // versa) and produce a tree the engine loader rejects on reload. The
        // moved subtree is dimensionally uniform, so comparing the moved node
        // against the new parent is sufficient; a move to top level is valid.
        if let Some(new_parent_id) = new_parent.as_deref() {
            let source_dim = self.scene_nodes[source_index].dimension();
            let parent_dim = self.node_dimension_for_id(new_parent_id);
            if source_dim != parent_dim {
                let child = source_id.to_string();
                self.console_entries.push(ConsoleEntry::warn(
                    format!(
                        "Cannot reparent {} node '{}' under {} node '{new_parent_id}': \
                         2D and 3D nodes cannot share a parent/child edge.",
                        source_dim.label(),
                        self.scene_nodes[source_index].label_for_status(),
                        parent_dim.label(),
                    ),
                    "world nodes",
                ));
                return Err(EditorStateError::MixedDimensionReparent {
                    child,
                    child_dim: source_dim.label(),
                    parent: new_parent_id.to_string(),
                    parent_dim: parent_dim.label(),
                });
            }
        }

        // The new parent's children, excluding the source, in their current order.
        let mut siblings = self
            .scene_nodes
            .iter()
            .filter(|node| {
                node.parent_id.as_deref() == new_parent.as_deref() && node.id != source_id
            })
            .map(|node| (node.order, node.id.clone()))
            .collect::<Vec<_>>();
        siblings.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
        let mut ordered_ids = siblings.into_iter().map(|(_, id)| id).collect::<Vec<_>>();

        let insert_at = match position {
            DropPosition::Inside => ordered_ids.len(),
            DropPosition::Before => ordered_ids
                .iter()
                .position(|id| id == target_id)
                .unwrap_or(ordered_ids.len()),
            DropPosition::After => ordered_ids
                .iter()
                .position(|id| id == target_id)
                .map(|index| index + 1)
                .unwrap_or(ordered_ids.len()),
        }
        .min(ordered_ids.len());
        ordered_ids.insert(insert_at, source_id.to_string());

        let source_name = self.scene_nodes[source_index].label_for_status();
        let mut after = self.current_scene_state();
        if let Some(node) = after.nodes.iter_mut().find(|node| node.id == source_id) {
            node.parent_id = new_parent.clone();
        }
        for (order, ordered_id) in ordered_ids.iter().enumerate() {
            if let Some(node) = after.nodes.iter_mut().find(|node| node.id == *ordered_id) {
                node.order = i32::try_from(order).unwrap_or(i32::MAX);
                node.refresh_inspector_fields();
            }
        }
        validate_scene_node_graph(&after.nodes)?;
        if after.nodes == self.scene_nodes {
            return Ok(());
        }
        after.selection = SelectionState::node(source_id.to_string());
        after.viewport_status = format!("Moved node: {source_name}");

        self.execute_command(EditorCommand::Scene {
            label: format!("Move {source_name}"),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    pub fn rename_selected_node(&mut self, name: &str) -> Result<(), EditorStateError> {
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before renaming.",
                "inspector",
            ));
            return Err(EditorStateError::NoSelectedNode);
        }
        let node_id = self.selected_node_id.clone();
        self.rename_node(&node_id, name)
    }

    pub fn rename_node(&mut self, node_id: &str, name: &str) -> Result<(), EditorStateError> {
        let name = name.trim();
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        if self.scene_nodes[index].name == name {
            return Ok(());
        }

        validate_scene_node_name(node_id, name)?;

        let old_name = self.scene_nodes[index].name.clone();
        let mut after = self.current_scene_state();
        after.nodes[index].name = name.to_string();
        after.nodes[index].refresh_inspector_fields();
        after.viewport_status = format!("Renamed node: {name}");

        self.execute_command(EditorCommand::Scene {
            label: format!("Rename node {old_name}"),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    pub fn reparent_node(
        &mut self,
        child_id: &str,
        new_parent_id: Option<&str>,
    ) -> Result<(), EditorStateError> {
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == child_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{child_id}' no longer exists."),
                "world nodes",
            ));
            return Err(EditorStateError::InvalidNodeId(child_id.to_string()));
        };

        if let Some(new_parent_id) = new_parent_id {
            if !self.scene_nodes.iter().any(|node| node.id == new_parent_id) {
                self.console_entries.push(ConsoleEntry::warn(
                    format!("Parent node '{new_parent_id}' no longer exists."),
                    "world nodes",
                ));
                return Err(EditorStateError::InvalidParentNodeId(
                    new_parent_id.to_string(),
                ));
            }
        }

        if self.scene_nodes[index].parent_id.as_deref() == new_parent_id {
            return Ok(());
        }

        // Reject a dimension mismatch before mutating: the engine rejects a 2D
        // child under a 3D parent (and vice versa), and the moved subtree is
        // dimensionally uniform, so comparing the moved node against the new
        // parent is sufficient. Moving to top level (no parent) is always valid.
        if let Some(new_parent_id) = new_parent_id {
            let child_dim = self.scene_nodes[index].dimension();
            let parent_dim = self.node_dimension_for_id(new_parent_id);
            if child_dim != parent_dim {
                let child = self.scene_nodes[index].id.clone();
                self.console_entries.push(ConsoleEntry::warn(
                    format!(
                        "Cannot reparent {} node '{}' under {} node '{new_parent_id}': \
                         2D and 3D nodes cannot share a parent/child edge.",
                        child_dim.label(),
                        self.scene_nodes[index].label_for_status(),
                        parent_dim.label(),
                    ),
                    "world nodes",
                ));
                return Err(EditorStateError::MixedDimensionReparent {
                    child,
                    child_dim: child_dim.label(),
                    parent: new_parent_id.to_string(),
                    parent_dim: parent_dim.label(),
                });
            }
        }

        let order = self.next_sibling_order(new_parent_id);
        let child_name = self.scene_nodes[index].label_for_status();

        let mut after = self.current_scene_state();
        after.nodes[index].parent_id = new_parent_id.map(str::to_string);
        after.nodes[index].order = order;
        after.nodes[index].refresh_inspector_fields();
        validate_scene_node_graph(&after.nodes)?;
        after.viewport_status = format!("Reparented node: {child_name}");

        self.execute_command(EditorCommand::Scene {
            label: format!("Reparent {child_name}"),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    pub fn reorder_node(
        &mut self,
        node_id: &str,
        sibling_index: i32,
    ) -> Result<(), EditorStateError> {
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "world nodes",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };
        let parent_id = self.scene_nodes[index].parent_id.clone();
        let node_name = self.scene_nodes[index].label_for_status();
        let mut sibling_ids = self
            .scene_nodes
            .iter()
            .filter(|node| node.parent_id == parent_id && node.id != node_id)
            .map(|node| (node.order, node.id.clone()))
            .collect::<Vec<_>>();
        sibling_ids.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));

        let insert_at = usize::try_from(sibling_index.max(0))
            .unwrap_or_default()
            .min(sibling_ids.len());
        let mut ordered_ids = sibling_ids
            .into_iter()
            .map(|(_, id)| id)
            .collect::<Vec<_>>();
        ordered_ids.insert(insert_at, node_id.to_string());

        let mut after = self.current_scene_state();
        for (order, ordered_id) in ordered_ids.iter().enumerate() {
            if let Some(node) = after.nodes.iter_mut().find(|node| node.id == *ordered_id) {
                node.order = i32::try_from(order).unwrap_or(i32::MAX);
                node.refresh_inspector_fields();
            }
        }
        validate_scene_node_graph(&after.nodes)?;
        if after.nodes == self.scene_nodes {
            return Ok(());
        }
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Reordered node: {node_name}");

        self.execute_command(EditorCommand::Scene {
            label: format!("Reorder {node_name}"),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    pub fn set_node_transform(
        &mut self,
        node_id: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> Result<(), EditorStateError> {
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        let mut next_node = self.scene_nodes[index].clone();
        next_node.position = position;
        next_node.rotation = rotation;
        next_node.scale = scale;
        validate_scene_node_transform(&next_node)?;

        if next_node.position == self.scene_nodes[index].position
            && next_node.rotation == self.scene_nodes[index].rotation
            && next_node.scale == self.scene_nodes[index].scale
        {
            return Ok(());
        }

        next_node.refresh_inspector_fields();
        let label_name = self.scene_nodes[index].label_for_status();
        let mut after = self.current_scene_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Edited {label_name} transform.");

        self.execute_command(EditorCommand::Scene {
            label: format!("Edit {label_name} transform"),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    pub fn set_node_active(&mut self, node_id: &str, active: bool) -> Result<(), EditorStateError> {
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == node_id) else {
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };
        if self.scene_nodes[index].active == active {
            return Ok(());
        }

        let mut next_node = self.scene_nodes[index].clone();
        next_node.active = active;
        set_editor_metadata_bool(&mut next_node.components, "active", active);
        next_node.refresh_inspector_fields();

        let label_name = self.scene_nodes[index].label_for_status();
        let mut after = self.current_scene_state();
        after.nodes[index] = next_node;
        after.viewport_status = format!("Set {label_name} active state to {active}.");

        self.execute_command(EditorCommand::Scene {
            label: format!("Set {label_name} active state"),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    pub fn attach_component_to_node(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> Result<(), EditorStateError> {
        let descriptor = self
            .find_component_descriptor(component)
            .cloned()
            .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };
        if self.scene_nodes[index]
            .components
            .contains_key(&descriptor.name)
        {
            return Ok(());
        }

        let mut next_node = self.scene_nodes[index].clone();
        next_node.components.insert(
            descriptor.name.clone(),
            toml::Value::Table(component_default_table(&descriptor)),
        );
        next_node.refresh_inspector_fields();

        let label_name = self.scene_nodes[index].label_for_status();
        let mut after = self.current_scene_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Attached {} to {label_name}.", descriptor.display_name);

        self.execute_command(EditorCommand::Scene {
            label: format!("Attach {} to {label_name}", descriptor.display_name),
            before: self.current_scene_state(),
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
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };
        if !self.scene_nodes[index]
            .components
            .contains_key(&descriptor.name)
        {
            return Err(EditorStateError::ComponentNotAttached(descriptor.name));
        }

        let mut next_node = self.scene_nodes[index].clone();
        next_node.components.remove(&descriptor.name);
        next_node.refresh_inspector_fields();

        let label_name = self.scene_nodes[index].label_for_status();
        let mut after = self.current_scene_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Removed {} from {label_name}.", descriptor.display_name);

        self.execute_command(EditorCommand::Scene {
            label: format!("Remove {} from {label_name}", descriptor.display_name),
            before: self.current_scene_state(),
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
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };
        if !self.scene_nodes[index]
            .components
            .contains_key(&descriptor.name)
        {
            return Err(EditorStateError::ComponentNotAttached(
                descriptor.name.clone(),
            ));
        }

        let mut next_node = self.scene_nodes[index].clone();
        next_node.components.insert(
            descriptor.name.clone(),
            toml::Value::Table(component_default_table(&descriptor)),
        );
        next_node.refresh_inspector_fields();

        let label_name = self.scene_nodes[index].label_for_status();
        let mut after = self.current_scene_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Reset {} on {label_name}.", descriptor.display_name);

        self.execute_command(EditorCommand::Scene {
            label: format!("Reset {} on {label_name}", descriptor.display_name),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    pub fn set_selected_node_transform_field(
        &mut self,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before editing transform.",
                "inspector",
            ));
            return Err(EditorStateError::NoSelectedNode);
        };
        let node_id = self.selected_node_id.clone();
        self.set_node_transform_field(&node_id, field, value)
    }

    pub fn set_node_transform_field(
        &mut self,
        node_id: &str,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        let mut next_node = self.scene_nodes[index].clone();
        match field {
            "position" => {
                next_node.position = parse_vec3(value)?;
            }
            "rotation" => {
                next_node.rotation = parse_quat(value)?;
            }
            "scale" => {
                next_node.scale = parse_vec3(value)?;
            }
            _ => {
                return Err(EditorStateError::InvalidTransformInput {
                    value: value.to_string(),
                    message: format!("unknown transform field '{field}'"),
                });
            }
        }
        validate_scene_node_transform(&next_node)?;

        if next_node.position == self.scene_nodes[index].position
            && next_node.rotation == self.scene_nodes[index].rotation
            && next_node.scale == self.scene_nodes[index].scale
        {
            return Ok(());
        }

        next_node.refresh_inspector_fields();
        let mut after = self.current_scene_state();
        after.nodes[index] = next_node;
        after.viewport_status = format!(
            "Edited {} transform.",
            self.scene_nodes[index].label_for_status()
        );

        self.execute_command(EditorCommand::Scene {
            label: format!(
                "Edit {} transform",
                self.scene_nodes[index].label_for_status()
            ),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    pub fn set_selected_node_component_field(
        &mut self,
        component: &str,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before editing components.",
                "inspector",
            ));
            return Err(EditorStateError::NoSelectedNode);
        }
        let node_id = self.selected_node_id.clone();
        self.set_node_component_field(&node_id, component, field, value)
    }

    pub fn set_node_component_field(
        &mut self,
        node_id: &str,
        component: &str,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        // `field` may be a nested path (`waypoints[2].speed`) addressing a value
        // inside a Table/Array field, or a plain top-level field name. A single
        // Key segment is the flat case and behaves exactly as before.
        let segments = parse_field_path(field).ok_or_else(|| {
            invalid_component_input(component, field, value, "malformed field path")
        })?;
        let nested = segments.len() > 1;
        let FieldPathSeg::Key(root_field) = segments[0].clone() else {
            return Err(invalid_component_input(
                component,
                field,
                value,
                "field path must start with a field name",
            ));
        };

        // Editing a field on an expanded prefab-instance member records a
        // delta on the owning instance root rather than mutating the node.
        if let Some(meta) = self.expansion.get(node_id).cloned() {
            if nested {
                return Err(invalid_component_input(
                    component,
                    field,
                    value,
                    "nested field editing on prefab instances is not supported yet",
                ));
            }
            return self.set_instance_override_field(&meta, component, field, value);
        }

        let Some(index) = self.scene_nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        // Resolve the leaf value's type: the root field's type for a flat edit,
        // or the type reached by walking the path for a nested one.
        let leaf_ty = {
            let descriptor = self
                .find_component_descriptor(component)
                .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
            let root_ty = &descriptor
                .fields
                .iter()
                .find(|candidate| candidate.name == root_field)
                .ok_or_else(|| EditorStateError::UnknownComponentField {
                    component: component.to_string(),
                    field: root_field.clone(),
                })?
                .ty;
            resolve_leaf_type(root_ty, &segments[1..])
                .ok_or_else(|| {
                    invalid_component_input(
                        component,
                        field,
                        value,
                        "field path does not match the component's shape",
                    )
                })?
                .clone()
        };
        let parsed = parse_component_field_value(&leaf_ty, value, component, field)?;

        let mut next_node = self.scene_nodes[index].clone();
        {
            let table = ensure_component_table(&mut next_node.components, component);
            if !nested && table.get(&root_field) == Some(&parsed) {
                return Ok(());
            }
            set_field_path_value(table, &segments, parsed)
                .map_err(|message| invalid_component_input(component, field, value, message))?;
        }
        next_node.refresh_inspector_fields();

        let label_name = self.scene_nodes[index].label_for_status();
        let mut after = self.current_scene_state();
        after.nodes[index] = next_node;
        after.viewport_status = format!("Edited {label_name} {component}.");

        self.execute_command(EditorCommand::Scene {
            label: format!("Edit {label_name} {component}.{field}"),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    /// Insert / remove / reorder an element of an array field inside the selected
    /// node's component. `path` addresses the array (e.g. `waypoints` or
    /// `groups[0].items`). Inserts append a default-valued element typed from the
    /// array's element type.
    pub fn mutate_selected_node_component_array(
        &mut self,
        component: &str,
        path: &str,
        op: ComponentArrayOp,
    ) -> Result<(), EditorStateError> {
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before editing components.",
                "inspector",
            ));
            return Err(EditorStateError::NoSelectedNode);
        }
        let node_id = self.selected_node_id.clone();
        self.mutate_node_component_array(&node_id, component, path, op)
    }

    /// Insert / remove / reorder an element of an array field inside the named
    /// node's component, without changing the current selection. The selected
    /// variant delegates here after resolving the active node.
    pub fn mutate_node_component_array(
        &mut self,
        node_id: &str,
        component: &str,
        path: &str,
        op: ComponentArrayOp,
    ) -> Result<(), EditorStateError> {
        let segments = parse_field_path(path)
            .ok_or_else(|| invalid_component_input(component, path, "", "malformed field path"))?;
        let FieldPathSeg::Key(root_field) = segments[0].clone() else {
            return Err(invalid_component_input(
                component,
                path,
                "",
                "field path must start with a field name",
            ));
        };
        if self.expansion.contains_key(node_id) {
            return Err(invalid_component_input(
                component,
                path,
                "",
                "array editing on prefab instances is not supported yet",
            ));
        }
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        // Resolve the array's element type for default-valued inserts.
        let element_ty = {
            let descriptor = self
                .find_component_descriptor(component)
                .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
            let root_ty = &descriptor
                .fields
                .iter()
                .find(|candidate| candidate.name == root_field)
                .ok_or_else(|| EditorStateError::UnknownComponentField {
                    component: component.to_string(),
                    field: root_field.clone(),
                })?
                .ty;
            match resolve_leaf_type(root_ty, &segments[1..]) {
                Some(FieldType::Array { element }) => (**element).clone(),
                _ => {
                    return Err(invalid_component_input(
                        component,
                        path,
                        "",
                        "field path does not point to an array",
                    ))
                }
            }
        };

        let mut next_node = self.scene_nodes[index].clone();
        {
            let table = ensure_component_table(&mut next_node.components, component);
            let array = array_at_path(table, &segments)
                .map_err(|message| invalid_component_input(component, path, "", message))?;
            match op {
                ComponentArrayOp::Insert => array.push(default_toml_for_type(&element_ty)),
                ComponentArrayOp::Remove(i) => {
                    if i >= array.len() {
                        return Err(invalid_component_input(
                            component,
                            path,
                            "",
                            "array index out of bounds",
                        ));
                    }
                    array.remove(i);
                }
                ComponentArrayOp::Move { from, to } => {
                    if from >= array.len() || to >= array.len() {
                        return Err(invalid_component_input(
                            component,
                            path,
                            "",
                            "array index out of bounds",
                        ));
                    }
                    let value = array.remove(from);
                    array.insert(to, value);
                }
            }
        }
        next_node.refresh_inspector_fields();

        let label_name = self.scene_nodes[index].label_for_status();
        let mut after = self.current_scene_state();
        after.nodes[index] = next_node;
        after.viewport_status = format!("Edited {label_name} {component}.");
        self.execute_command(EditorCommand::Scene {
            label: format!("Edit {label_name} {component}.{path}"),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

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

    /// Record (or clear) a component-field override on the prefab instance that
    /// owns the expanded node described by `meta`. Writing a value equal to the
    /// prefab baseline removes the delta (auto-revert), keeping the stored
    /// `overrides` table minimal.
    fn set_instance_override_field(
        &mut self,
        meta: &ExpansionMeta,
        component: &str,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        let field_ty = self.component_field_type(component, field)?;
        let parsed = parse_component_field_value(&field_ty, value, component, field)?;
        let baseline = meta
            .prefab_baseline_components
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
            &meta.prefab_node_key,
            component,
            field,
            delta,
            "Override",
        )
    }

    /// Revert a single overridden property on a prefab instance back to its
    /// prefab baseline by removing the delta. `entity` may be the instance root
    /// or any expanded descendant.
    pub fn revert_instance_property(
        &mut self,
        entity: &str,
        component: &str,
        field: &str,
    ) -> Result<(), EditorStateError> {
        let meta = self
            .expansion
            .get(entity)
            .cloned()
            .ok_or_else(|| EditorStateError::NoSelectedNode)?;
        self.apply_override_delta(
            &meta.instance_root_id,
            &meta.prefab_node_key,
            component,
            field,
            None,
            "Revert",
        )
    }

    /// Drop every override on the prefab instance owning `entity`, restoring the
    /// instance entirely to the prefab.
    pub fn revert_all_instance_overrides(&mut self, entity: &str) -> Result<(), EditorStateError> {
        let root_id = self
            .expansion
            .get(entity)
            .map(|meta| meta.instance_root_id.clone())
            .ok_or_else(|| EditorStateError::NoSelectedNode)?;
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == root_id) else {
            return Err(EditorStateError::NoSelectedNode);
        };
        if self.scene_nodes[index].overrides.is_none() {
            return Ok(());
        }
        let mut next_root = self.scene_nodes[index].clone();
        next_root.overrides = None;
        next_root.refresh_inspector_fields();
        let label_name = self.scene_nodes[index].label_for_status();
        let mut after = self.current_scene_state();
        after.nodes[index] = next_root;
        after.viewport_status = format!("Reverted all overrides on {label_name}.");
        self.execute_command(EditorCommand::Scene {
            label: format!("Revert all overrides on {label_name}"),
            before: self.current_scene_state(),
            after,
        });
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
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == root_id) else {
            return Err(EditorStateError::NoSelectedNode);
        };
        let mut overrides = self.scene_nodes[index]
            .overrides
            .clone()
            .unwrap_or_default();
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
        if next_overrides == self.scene_nodes[index].overrides {
            return Ok(());
        }
        let mut next_root = self.scene_nodes[index].clone();
        next_root.overrides = next_overrides;
        next_root.refresh_inspector_fields();
        let label_name = self.scene_nodes[index].label_for_status();
        let mut after = self.current_scene_state();
        after.nodes[index] = next_root;
        after.viewport_status = format!("{verb} {label_name} {component}.{field}.");
        self.execute_command(EditorCommand::Scene {
            label: format!("{verb} {label_name} {component}.{field}"),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    /// Insert a new node-asset instance referencing `node_asset_path`, optionally
    /// parented to `parent_id`, select it, and record an undoable command.
    /// Returns the new node id.
    pub fn instantiate_node_asset(
        &mut self,
        node_asset_path: &str,
        parent_id: Option<String>,
    ) -> Result<String, EditorStateError> {
        if self.scene_document.is_none() {
            return Err(EditorStateError::NoSceneDocument);
        }
        if let Some(parent) = &parent_id {
            if !self.expanded_nodes.iter().any(|node| &node.id == parent) {
                return Err(EditorStateError::MissingParent {
                    node_id: "<new prefab instance>".to_string(),
                    parent_id: parent.clone(),
                });
            }
        }
        let new_id = Uuid::new_v4().to_string();
        let name = node_asset_instance_name(node_asset_path);
        let mut node = SceneNode::new(&new_id, name);
        node.parent_id = parent_id;
        node.instance = Some(node_asset_path.to_string());
        node.refresh_inspector_fields();

        let mut after = self.current_scene_state();
        after.nodes.push(node);
        after.selection = SelectionState::node(new_id.clone());
        after.viewport_status = format!("Instantiated node asset {node_asset_path}.");
        self.execute_command(EditorCommand::Scene {
            label: format!("Instantiate node asset {node_asset_path}"),
            before: self.current_scene_state(),
            after,
        });
        Ok(new_id)
    }

    /// Whether `entity` is part of a prefab instance, and the prefab path if so.
    pub fn instance_info(&self, entity: &str) -> Option<&str> {
        self.expansion
            .get(entity)
            .map(|meta| meta.prefab_path.as_str())
    }

    /// Commit an inline edit to a serialized C# script field. Mirrors
    /// [`set_selected_node_component_field`]: it locates the script sub-table in
    /// `node.scripts`, coerces `value` to match the existing field's TOML type,
    /// and records an undoable scene command. Editing is type-preserving, so the
    /// new value never changes the field's base type (an integer stays an
    /// integer, a float stays a float). A no-op edit returns `Ok(())` without
    /// pushing a command.
    pub fn set_selected_node_script_field(
        &mut self,
        script: &str,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before editing scripts.",
                "inspector",
            ));
            return Err(EditorStateError::NoSelectedNode);
        }
        let node_id = self.selected_node_id.clone();
        self.set_node_script_field(&node_id, script, field, value)
    }

    pub fn set_node_script_field(
        &mut self,
        node_id: &str,
        script: &str,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        let existing = {
            let table = self.scene_nodes[index]
                .scripts
                .get(script)
                .and_then(toml::Value::as_table)
                .ok_or_else(|| EditorStateError::UnknownScript {
                    script: script.to_string(),
                })?;
            table
                .get(field)
                .cloned()
                .ok_or_else(|| EditorStateError::UnknownScriptField {
                    script: script.to_string(),
                    field: field.to_string(),
                })?
        };
        let parsed = parse_script_field_value(&existing, value, script, field)?;
        if parsed == existing {
            return Ok(());
        }

        let mut next_node = self.scene_nodes[index].clone();
        {
            let table = next_node
                .scripts
                .get_mut(script)
                .and_then(toml::Value::as_table_mut)
                .expect("script sub-table existed when the field was read above");
            table.insert(field.to_string(), parsed);
        }
        next_node.refresh_inspector_fields();

        let label_name = self.scene_nodes[index].label_for_status();
        let mut after = self.current_scene_state();
        after.nodes[index] = next_node;
        after.viewport_status = format!("Edited {label_name} {script}.");

        self.execute_command(EditorCommand::Scene {
            label: format!("Edit {label_name} {script}.{field}"),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    pub fn attach_script_to_selected_node(
        &mut self,
        script_name: &str,
    ) -> Result<(), EditorStateError> {
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before attaching a script.",
                "inspector",
            ));
            return Err(EditorStateError::NoSelectedNode);
        }
        let node_id = self.selected_node_id.clone();
        self.attach_script_to_node(&node_id, script_name)
    }

    /// Attach a compiled C# script (by full or short type name) to a specific
    /// node, mirroring [`Self::attach_component_to_node`]. The script is
    /// resolved against the generated script manifest, not source
    /// filenames, and serialized into the node's `scripts` table.
    pub fn attach_script_to_node(
        &mut self,
        node_id: &str,
        script_name: &str,
    ) -> Result<(), EditorStateError> {
        let script_name = normalize_script_name(script_name)?;
        let script_name = self.resolve_script_behavior_name(&script_name)?;
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        if self.scene_nodes[index].scripts.contains_key(&script_name) {
            self.console_entries.push(ConsoleEntry::info(
                format!("Script {script_name} is already attached."),
                "inspector",
            ));
            return Ok(());
        }

        let mut next_node = self.scene_nodes[index].clone();
        next_node
            .scripts
            .insert(script_name.clone(), toml::Value::Table(toml::Table::new()));
        next_node.refresh_inspector_fields();

        let label_name = self.scene_nodes[index].label_for_status();
        let mut after = self.current_scene_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Attached script {script_name} to {label_name}.");

        self.execute_command(EditorCommand::Scene {
            label: format!("Attach script {script_name} to {label_name}"),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    /// Detach a previously attached C# script from a node. Accepts either the
    /// attached key or a fully-qualified name whose short form matches.
    pub fn detach_script_from_node(
        &mut self,
        node_id: &str,
        script_name: &str,
    ) -> Result<(), EditorStateError> {
        let script_name = normalize_script_name(script_name)?;
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        let Some(attached_key) = attached_script_key(&self.scene_nodes[index], &script_name) else {
            return Err(EditorStateError::UnknownScript {
                script: script_name,
            });
        };

        let mut next_node = self.scene_nodes[index].clone();
        next_node.scripts.remove(&attached_key);
        next_node.refresh_inspector_fields();

        let label_name = self.scene_nodes[index].label_for_status();
        let mut after = self.current_scene_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Detached script {attached_key} from {label_name}.");

        self.execute_command(EditorCommand::Scene {
            label: format!("Detach script {attached_key} from {label_name}"),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    pub fn set_script_enabled_on_node(
        &mut self,
        node_id: &str,
        script_name: &str,
        enabled: bool,
    ) -> Result<(), EditorStateError> {
        let script_name = normalize_script_name(script_name)?;
        let Some(index) = self.scene_nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };
        let Some(attached_key) = attached_script_key(&self.scene_nodes[index], &script_name) else {
            return Err(EditorStateError::UnknownScript {
                script: script_name,
            });
        };

        let Some(current_table) = self.scene_nodes[index]
            .scripts
            .get(&attached_key)
            .and_then(toml::Value::as_table)
        else {
            return Err(EditorStateError::InvalidScriptTable {
                script: attached_key,
            });
        };
        if script_table_enabled(current_table) == enabled {
            return Ok(());
        }

        let mut next_node = self.scene_nodes[index].clone();
        let Some(next_table) = next_node
            .scripts
            .get_mut(&attached_key)
            .and_then(toml::Value::as_table_mut)
        else {
            return Err(EditorStateError::InvalidScriptTable {
                script: attached_key,
            });
        };
        set_script_table_enabled(next_table, enabled);
        next_node.refresh_inspector_fields();

        let label_name = self.scene_nodes[index].label_for_status();
        let mut after = self.current_scene_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = if enabled {
            format!("Enabled script {attached_key} on {label_name}.")
        } else {
            format!("Disabled script {attached_key} on {label_name}.")
        };

        self.execute_command(EditorCommand::Scene {
            label: if enabled {
                format!("Enable script {attached_key} on {label_name}")
            } else {
                format!("Disable script {attached_key} on {label_name}")
            },
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    /// List compiled script types that can still be attached to the given
    /// node (i.e. not already present in the node's `scripts` table), sorted.
    pub fn attachable_scripts(&self, node_id: &str) -> Vec<String> {
        let attached: HashSet<&str> = self
            .scene_nodes
            .iter()
            .find(|node| node.id == node_id)
            .map(|node| node.scripts.keys().map(String::as_str).collect())
            .unwrap_or_default();
        let mut names: Vec<String> = self
            .script_behaviors
            .iter()
            .filter(|behavior| {
                !attached.contains(behavior.simple_name.as_str())
                    && !attached.contains(behavior.full_name.as_str())
            })
            .map(|behavior| behavior.full_name.clone())
            .collect();
        names.sort();
        names.dedup();
        names
    }

    fn resolve_script_behavior_name(&self, script_name: &str) -> Result<String, EditorStateError> {
        if let Some(reason) = &self.script_behavior_discovery_error {
            return Err(EditorStateError::ScriptBehaviorDiscoveryUnavailable(
                reason.clone(),
            ));
        }
        let short_name = script_name.rsplit('.').next().unwrap_or(script_name);
        if let Some(behavior) = self
            .script_behaviors
            .iter()
            .find(|behavior| behavior.full_name == script_name)
        {
            return Ok(behavior.simple_name.clone());
        }

        let matches = self
            .script_behaviors
            .iter()
            .filter(|behavior| behavior.simple_name == short_name)
            .collect::<Vec<_>>();
        match matches.as_slice() {
            [behavior] => Ok(behavior.simple_name.clone()),
            [] => Err(EditorStateError::MissingScriptBehavior(
                script_name.to_string(),
            )),
            many => Err(EditorStateError::AmbiguousScriptBehavior {
                short_name: short_name.to_string(),
                matches: many
                    .iter()
                    .map(|behavior| behavior.full_name.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            }),
        }
    }

    pub fn flush_selected_node_inspector(
        &mut self,
        name: &str,
        position: &str,
        rotation: &str,
        scale: &str,
    ) -> Result<(), EditorStateError> {
        if self.selected_node_id.is_empty() {
            return Ok(());
        }

        let Some(index) = self
            .scene_nodes
            .iter()
            .position(|node| node.id == self.selected_node_id)
        else {
            return Err(EditorStateError::NoSelectedNode);
        };

        let name = name.trim();
        validate_scene_node_name(&self.selected_node_id, name)?;
        let mut next_node = self.scene_nodes[index].clone();
        next_node.name = name.to_string();
        next_node.position = parse_vec3(position)?;
        next_node.rotation = parse_quat(rotation)?;
        next_node.scale = parse_vec3(scale)?;
        validate_scene_node_transform(&next_node)?;

        if next_node.name == self.scene_nodes[index].name
            && next_node.position == self.scene_nodes[index].position
            && next_node.rotation == self.scene_nodes[index].rotation
            && next_node.scale == self.scene_nodes[index].scale
        {
            return Ok(());
        }

        next_node.refresh_inspector_fields();
        let mut after = self.current_scene_state();
        let label_name = self.scene_nodes[index].label_for_status();
        after.nodes[index] = next_node;
        after.viewport_status = format!("Edited {label_name} inspector.");

        self.execute_command(EditorCommand::Scene {
            label: format!("Edit {label_name} inspector"),
            before: self.current_scene_state(),
            after,
        });
        Ok(())
    }

    pub fn mark_scene_saved(&mut self) {
        self.saved_scene_nodes = self.scene_nodes.clone();
        self.console_entries
            .push(ConsoleEntry::info("World saved.", "project"));
        self.viewport_status = "World saved.".to_string();
    }

    pub fn report_error(&mut self, message: impl Into<String>, source: impl Into<String>) {
        self.console_entries
            .push(ConsoleEntry::error(message, source));
    }

    pub fn report_info(&mut self, message: impl Into<String>, source: impl Into<String>) {
        self.console_entries
            .push(ConsoleEntry::info(message, source));
    }

    pub fn report_warn(&mut self, message: impl Into<String>, source: impl Into<String>) {
        self.console_entries
            .push(ConsoleEntry::warn(message, source));
    }

    pub fn undo(&mut self) -> Option<String> {
        let Some(command) = self.history.undo_stack.pop() else {
            self.console_entries
                .push(ConsoleEntry::warn("Nothing to undo.", "history"));
            return None;
        };

        let label = command.label().to_string();
        command.undo(self);
        self.history.redo_stack.push(command);
        self.console_entries
            .push(ConsoleEntry::info(format!("Undid {label}"), "history"));
        Some(label)
    }

    pub fn redo(&mut self) -> Option<String> {
        let Some(command) = self.history.redo_stack.pop() else {
            self.console_entries
                .push(ConsoleEntry::warn("Nothing to redo.", "history"));
            return None;
        };

        let label = command.label().to_string();
        command.redo(self);
        self.history.undo_stack.push(command);
        self.console_entries
            .push(ConsoleEntry::info(format!("Redid {label}"), "history"));
        Some(label)
    }

    pub fn next_undo_label(&self) -> Option<&str> {
        self.history.undo_label()
    }

    pub fn next_redo_label(&self) -> Option<&str> {
        self.history.redo_label()
    }

    pub fn snapshot(&self) -> EditorPanelSnapshot {
        let dirty_state = EditorDirtyState {
            scene: self.scene_nodes != self.saved_scene_nodes,
            asset_registry: self.assets != self.saved_assets,
            project_settings: self.project_settings_dirty,
            scripts: self.scripts_dirty,
        };
        let inspector_target = self.inspector_target();
        let inspector_target_id = if self.project_settings_target {
            String::new()
        } else if !inspector_target.node_id.is_empty() {
            inspector_target.node_id.clone()
        } else {
            inspector_target.asset_id.clone()
        };
        let inspector_target_type = if self.project_settings_target {
            "project-settings"
        } else if !inspector_target.node_id.is_empty() {
            "node"
        } else if !inspector_target.asset_id.is_empty() {
            "asset"
        } else {
            "none"
        };
        let inspector_selection_count = if inspector_target_type == "node" {
            if self.inspector_locked() {
                1
            } else {
                self.selected_node_ids.len()
            }
        } else {
            0
        };
        EditorPanelSnapshot {
            project_name: self.project_name.clone(),
            project_path: self.project_path.clone(),
            scene_nodes: self.expanded_nodes.clone(),
            inspector_fields: self.inspector_fields_for_target(&inspector_target),
            assets: self.assets.clone(),
            component_descriptors: self
                .component_manifest
                .as_ref()
                .map(|manifest| manifest.components.clone())
                .unwrap_or_default(),
            script_behaviors: self.script_behaviors.clone(),
            script_behavior_discovery_error: self.script_behavior_discovery_error.clone(),
            data_asset_types: self.data_asset_type_names.clone(),
            console_entries: self.console_entries.clone(),
            selected_node_id: self.selected_node_id.clone(),
            selected_node_ids: self.selected_node_ids.clone(),
            selected_node_name: self
                .expanded_nodes
                .iter()
                .find(|node| node.id == self.selected_node_id)
                .map(|node| node.name.clone())
                .unwrap_or_default(),
            selected_node_position: self
                .expanded_nodes
                .iter()
                .find(|node| node.id == self.selected_node_id)
                .map(|node| format_vec3_lossless(node.position))
                .unwrap_or_default(),
            selected_node_rotation: self
                .expanded_nodes
                .iter()
                .find(|node| node.id == self.selected_node_id)
                .map(|node| format_quat_lossless(node.rotation))
                .unwrap_or_default(),
            selected_node_scale: self
                .expanded_nodes
                .iter()
                .find(|node| node.id == self.selected_node_id)
                .map(|node| format_vec3_lossless(node.scale))
                .unwrap_or_default(),
            selected_asset_id: self.selected_asset_id.clone(),
            inspector_target_id,
            inspector_target_type: inspector_target_type.to_string(),
            inspector_selection_count,
            inspector_locked: self.inspector_locked(),
            inspector_debug: self.inspector_debug,
            asset_browser_folder: self.asset_browser_folder.clone(),
            active_tool: self.active_tool.clone(),
            viewport_status: self.viewport_status.clone(),
            is_world_dirty: dirty_state.scene,
            is_asset_registry_dirty: dirty_state.asset_registry,
            is_project_settings_dirty: dirty_state.project_settings,
            are_scripts_dirty: dirty_state.scripts,
            is_project_dirty: dirty_state.any(),
            dirty_state,
            can_save_world: self.scene_document.is_some(),
            can_undo: self.history.can_undo(),
            instance_baselines: self
                .expansion
                .iter()
                .map(|(id, meta)| (id.clone(), meta.prefab_baseline_components.clone()))
                .collect(),
            inspector_sections: self.inspector_sections_for_target(&inspector_target),
            selected_is_prefab_instance: self.expansion.contains_key(&inspector_target.node_id),
            selected_prefab_path: self
                .expansion
                .get(&inspector_target.node_id)
                .map(|meta| meta.prefab_path.clone()),
            // The state owns no job queue; the service overrides this with the
            // live jobs in `EditorService::snapshot`.
            jobs: Vec::new(),
            can_redo: self.history.can_redo(),
            undo_label: self.history.undo_label().unwrap_or_default().to_string(),
            redo_label: self.history.redo_label().unwrap_or_default().to_string(),
        }
    }

    fn node_inspector_fields(&self, node: &SceneNode) -> Vec<InspectorField> {
        let mut fields = node.inspector_fields.clone();
        fields.extend(self.component_inspector_fields(node));
        fields.extend(self.script_inspector_fields(node));
        fields
    }

    /// Build the inspector rows for the project-settings target: one section per
    /// injected settings category (group label = the category's display name),
    /// one editable row per schema field. Values come from the project's
    /// `ProjectSettings/<key>.acaciadata` file, falling back to an empty value
    /// when the file or key is absent (the schema carries no defaults). Fixed-size
    /// CSV array fields (e.g. the 32 layer-name slots) expand into one indexed
    /// row per slot.
    fn settings_inspector_fields(&self) -> Vec<InspectorField> {
        use crate::settings_fields::{
            editor_kind_for_settings_field, indexed_csv_len, indexed_field_key, indexed_label,
            qualified_field_key,
        };

        let project_dir = Path::new(&self.project_path);
        let mut fields = Vec::new();

        for category in &self.settings_categories {
            let table = read_settings_table(project_dir, &category.key);
            for section in &category.schema.sections {
                for field in &section.fields {
                    let (editor_kind, enum_variants, _editable) =
                        editor_kind_for_settings_field(&field.field_type, &field.variants);

                    if let Some(len) = indexed_csv_len(&category.key, &field.key) {
                        let slots = settings_csv_slots(table.as_ref(), &field.key, len);
                        for (index, slot_value) in slots.into_iter().enumerate() {
                            fields.push(InspectorField {
                                group: category.label.clone(),
                                name: indexed_label(&field.label, index),
                                value: slot_value,
                                editable: true,
                                field_key: qualified_field_key(
                                    &category.key,
                                    &indexed_field_key(&field.key, index),
                                ),
                                // The category lives in `field_key`; `component`
                                // stays empty so the row groups as a plain
                                // (non-removable) settings section, not a
                                // removable component.
                                component: String::new(),
                                editor_kind: editor_kind.to_string(),
                                enum_variants: enum_variants.clone(),
                                is_script: false,
                                is_overridden: false,
                                revert_value: None,
                                array_index: index as i32,
                                asset_type: None,
                            });
                        }
                        continue;
                    }

                    let value = table
                        .as_ref()
                        .and_then(|table| table.get(&field.key))
                        .map(format_settings_value)
                        .unwrap_or_default();
                    fields.push(InspectorField {
                        group: category.label.clone(),
                        name: field.label.clone(),
                        value,
                        editable: true,
                        field_key: qualified_field_key(&category.key, &field.key),
                        component: String::new(),
                        editor_kind: editor_kind.to_string(),
                        enum_variants,
                        is_script: false,
                        is_overridden: false,
                        revert_value: None,
                        array_index: -1,
                        asset_type: None,
                    });
                }
            }
        }

        fields
    }

    fn inspector_fields_for_target(&self, target: &SelectionState) -> Vec<InspectorField> {
        if self.project_settings_target {
            return self.settings_inspector_fields();
        }

        if let Some(node) = self
            .expanded_nodes
            .iter()
            .find(|node| node.id == target.node_id)
        {
            return self.node_inspector_fields(node);
        }

        if let Some(asset) = self.assets.iter().find(|asset| asset.id == target.asset_id) {
            return asset.inspector_fields.clone();
        }

        Vec::new()
    }

    /// The Inspector target's rows grouped into collapsible sections. World
    /// nodes include Node/Transform/component/script sections; assets use their
    /// registry/import metadata sections.
    fn current_inspector_sections(&self) -> Vec<InspectorSection> {
        self.inspector_sections_for_target(&self.inspector_target())
    }

    fn inspector_sections_for_target(&self, target: &SelectionState) -> Vec<InspectorSection> {
        if self.project_settings_target {
            return group_fields_into_sections(
                self.settings_inspector_fields(),
                &self.collapsed_sections,
            );
        }

        if let Some(node) = self
            .expanded_nodes
            .iter()
            .find(|node| node.id == target.node_id)
        {
            let mut sections = group_fields_into_sections(
                self.node_inspector_fields(node),
                &self.collapsed_sections,
            );
            for section in &mut sections {
                if section.kind == SectionKind::Script {
                    section.enabled = node.script_enabled(&section.component);
                }
            }
            return sections;
        }

        if let Some(asset) = self.assets.iter().find(|asset| asset.id == target.asset_id) {
            return group_fields_into_sections(
                asset.inspector_fields.clone(),
                &self.collapsed_sections,
            );
        }

        Vec::new()
    }

    /// Toggle a section's collapsed state (pure UI state, not undoable).
    pub fn toggle_section_fold(&mut self, fold_key: &str) {
        if !self.collapsed_sections.remove(fold_key) {
            self.collapsed_sections.insert(fold_key.to_string());
        }
    }

    /// Collapse or expand every section of the selected node.
    pub fn set_all_sections_folded(&mut self, collapsed: bool) {
        if !collapsed {
            self.collapsed_sections.clear();
            return;
        }
        for section in self.current_inspector_sections() {
            self.collapsed_sections.insert(section.fold_key);
        }
    }

    fn find_component_descriptor(&self, name: &str) -> Option<&ComponentDescriptor> {
        self.component_manifest
            .as_ref()?
            .components
            .iter()
            .find(|descriptor| {
                descriptor.name == name
                    || descriptor.key.as_str() == name
                    || descriptor.id.to_string() == name
                    || (!descriptor.display_name.is_empty() && descriptor.display_name == name)
            })
    }

    fn component_inspector_fields(&self, node: &SceneNode) -> Vec<InspectorField> {
        let mut fields = Vec::new();
        for (component_name, component_value) in &node.components {
            if component_name == EDITOR_METADATA_COMPONENT {
                continue;
            }
            let Some(descriptor) = self.find_component_descriptor(component_name) else {
                fields.extend(raw_component_rows(component_name, component_value));
                continue;
            };

            let group = if descriptor.display_name.is_empty() {
                component_name.as_str()
            } else {
                descriptor.display_name.as_str()
            };
            let stored_table = component_value.as_table();
            for field in &descriptor.fields {
                if !field.visibility.editor_visible {
                    continue;
                }
                let stored = stored_table.and_then(|table| table.get(&field.name));
                let value = format_component_field(&field.ty, stored, field.default_value.as_ref());
                let name = if field.display_name.is_empty() {
                    field.name.as_str()
                } else {
                    field.display_name.as_str()
                };
                let (editor_kind, enum_variants, editable) = editor_kind_for_field(&field.ty);

                // An array of an inline-editable element type expands into one
                // header row (element count) plus one editable row per element,
                // so each element can be edited in place via `name[i]`. This is
                // gated to non-instance nodes because nested writes on prefab
                // members are not supported yet (mirrors the write-path guard in
                // `set_node_component_field`). Arrays of non-editable elements
                // (nested arrays, tables, bytes, custom) and instance members
                // keep the single read-only summary row below.
                if let FieldType::Array { element } = &field.ty {
                    let (elem_kind, elem_variants, elem_editable) = editor_kind_for_field(element);
                    if elem_editable && !self.expansion.contains_key(&node.id) {
                        let elements = stored.and_then(toml::Value::as_array);
                        let count = elements.map(Vec::len).unwrap_or(0);
                        fields.push(InspectorField {
                            group: group.to_string(),
                            name: name.to_string(),
                            value: count.to_string(),
                            editable: true,
                            field_key: field.name.clone(),
                            component: component_name.clone(),
                            editor_kind: "array-header".to_string(),
                            enum_variants: Vec::new(),
                            is_script: false,
                            is_overridden: false,
                            revert_value: None,
                            array_index: -1,
                            asset_type: None,
                        });
                        if let Some(items) = elements {
                            for (index, item) in items.iter().enumerate() {
                                fields.push(InspectorField {
                                    group: group.to_string(),
                                    name: format!("[{index}]"),
                                    value: format_component_toml(element, item),
                                    editable: elem_editable,
                                    field_key: format!("{}[{index}]", field.name),
                                    component: component_name.clone(),
                                    editor_kind: elem_kind.to_string(),
                                    enum_variants: elem_variants.clone(),
                                    is_script: false,
                                    is_overridden: false,
                                    revert_value: None,
                                    array_index: index as i32,
                                    asset_type: asset_type_for_field(element),
                                });
                            }
                        }
                        continue;
                    }
                }

                // Override status: compare the effective value against the prefab
                // baseline for this expanded node (only set for instance members).
                let (is_overridden, revert_value) = self
                    .expansion
                    .get(&node.id)
                    .map(|meta| {
                        let baseline_stored = meta
                            .prefab_baseline_components
                            .get(component_name)
                            .and_then(toml::Value::as_table)
                            .and_then(|table| table.get(&field.name));
                        let baseline = format_component_field(
                            &field.ty,
                            baseline_stored,
                            field.default_value.as_ref(),
                        );
                        if baseline == value {
                            (false, None)
                        } else {
                            (true, Some(baseline))
                        }
                    })
                    .unwrap_or((false, None));
                fields.push(InspectorField {
                    group: group.to_string(),
                    name: name.to_string(),
                    value,
                    editable,
                    // The backend routes on the descriptor field NAME, not the
                    // display name shown in `name` above.
                    field_key: field.name.clone(),
                    component: component_name.clone(),
                    editor_kind: editor_kind.to_string(),
                    enum_variants,
                    is_script: false,
                    is_overridden,
                    revert_value,
                    array_index: -1,
                    asset_type: asset_type_for_field(&field.ty),
                });
            }
        }
        fields
    }

    /// Build typed inspector rows for the node's attached C# scripts, driven by
    /// the serialized field values in `node.scripts`. Each script renders as a
    /// labeled group (the script key) with one row per serialized field; the row
    /// editor kind and editability are inferred from the TOML value's base type
    /// via [`editor_kind_for_script_value`]. An empty script table still emits a
    /// single read-only row so the attachment stays visible.
    fn script_inspector_fields(&self, node: &SceneNode) -> Vec<InspectorField> {
        let mut fields = Vec::new();
        for (script_name, script_value) in &node.scripts {
            let Some(table) = script_value.as_table() else {
                // Defensive: a non-table script value should not occur, but keep
                // it visible as a read-only row rather than dropping it.
                fields.push(InspectorField {
                    group: script_name.clone(),
                    name: "Script".to_string(),
                    value: scalar_toml_string(script_value),
                    editable: false,
                    field_key: String::new(),
                    component: script_name.clone(),
                    editor_kind: "none".to_string(),
                    enum_variants: Vec::new(),
                    is_script: true,
                    is_overridden: false,
                    revert_value: None,
                    array_index: -1,
                    asset_type: None,
                });
                continue;
            };

            let visible_fields = table
                .iter()
                .filter(|(field_name, _)| field_name.as_str() != SCRIPT_METADATA_TABLE)
                .collect::<Vec<_>>();

            fields.push(InspectorField {
                group: script_name.clone(),
                name: "Script".to_string(),
                value: script_name.clone(),
                editable: false,
                field_key: String::new(),
                component: script_name.clone(),
                editor_kind: "none".to_string(),
                enum_variants: Vec::new(),
                is_script: true,
                is_overridden: false,
                revert_value: None,
                array_index: -1,
                asset_type: None,
            });

            for (field_name, field_value) in visible_fields {
                let (editor_kind, editable) = editor_kind_for_script_value(field_value);
                fields.push(InspectorField {
                    group: script_name.clone(),
                    name: field_name.clone(),
                    value: format_script_field(field_value),
                    editable,
                    field_key: field_name.clone(),
                    component: script_name.clone(),
                    editor_kind: editor_kind.to_string(),
                    enum_variants: Vec::new(),
                    is_script: true,
                    is_overridden: false,
                    revert_value: None,
                    array_index: -1,
                    asset_type: None,
                });
            }
        }
        fields
    }

    fn execute_command(&mut self, command: EditorCommand) {
        let label = command.label().to_string();
        command.redo(self);
        self.history.push(command);
        self.console_entries
            .push(ConsoleEntry::info(label, "command"));
    }

    fn current_selection(&self) -> SelectionState {
        if !self.selected_node_id.is_empty() {
            return SelectionState::node(self.selected_node_id.clone());
        }

        if !self.selected_asset_id.is_empty() {
            return SelectionState::asset(self.selected_asset_id.clone());
        }

        SelectionState::empty()
    }

    fn inspector_target(&self) -> SelectionState {
        self.validated_inspector_lock()
            .unwrap_or_else(|| self.current_selection())
    }

    fn validated_inspector_lock(&self) -> Option<SelectionState> {
        self.inspector_locked_target
            .as_ref()
            .filter(|target| self.target_exists(target))
            .cloned()
    }

    fn clear_stale_inspector_lock(&mut self) {
        if self
            .inspector_locked_target
            .as_ref()
            .is_some_and(|target| !self.target_exists(target))
        {
            self.inspector_locked_target = None;
        }
    }

    fn target_exists(&self, target: &SelectionState) -> bool {
        if !target.node_id.is_empty() {
            return self
                .expanded_nodes
                .iter()
                .any(|node| node.id == target.node_id);
        }
        if !target.asset_id.is_empty() {
            return self.assets.iter().any(|asset| asset.id == target.asset_id);
        }
        false
    }

    fn apply_selection_state(&mut self, selection: &SelectionState, viewport_status: &str) {
        if !selection.node_id.is_empty()
            && !self
                .expanded_nodes
                .iter()
                .any(|node| node.id == selection.node_id)
        {
            self.selected_node_id.clear();
            self.selected_asset_id.clear();
            self.viewport_status = "Selection target no longer exists.".to_string();
            self.console_entries.push(ConsoleEntry::warn(
                "Selection target no longer exists.",
                "history",
            ));
            return;
        }

        if !selection.asset_id.is_empty()
            && !self
                .assets
                .iter()
                .any(|asset| asset.id == selection.asset_id)
        {
            self.selected_node_id.clear();
            self.selected_asset_id.clear();
            self.viewport_status = "Selection target no longer exists.".to_string();
            self.console_entries.push(ConsoleEntry::warn(
                "Selection target no longer exists.",
                "history",
            ));
            return;
        }

        // Applying any concrete node/asset selection restores the normal
        // inspector, leaving the project-settings target mode.
        if !selection.node_id.is_empty() || !selection.asset_id.is_empty() {
            self.project_settings_target = false;
        }

        self.selected_node_id = selection.node_id.clone();
        self.selected_asset_id = selection.asset_id.clone();
        // Any selection change collapses the multi-selection set to the new
        // active node (Unity-style: a plain click clears the extra selection).
        // `select_nodes` re-widens the set immediately after this applies.
        self.selected_node_ids = if selection.node_id.is_empty() {
            Vec::new()
        } else {
            vec![selection.node_id.clone()]
        };
        self.viewport_status = viewport_status.to_string();
    }

    fn current_scene_state(&self) -> SceneState {
        SceneState {
            nodes: self.scene_nodes.clone(),
            selection: self.current_selection(),
            viewport_status: self.viewport_status.clone(),
        }
    }

    fn current_asset_state(&self) -> AssetState {
        AssetState {
            assets: self.assets.clone(),
            selection: self.current_selection(),
            viewport_status: self.viewport_status.clone(),
        }
    }

    fn apply_scene_state(&mut self, scene_state: &SceneState) {
        self.scene_nodes = scene_state.nodes.clone();
        self.rebuild_expanded();
        self.apply_selection_state(&scene_state.selection, &scene_state.viewport_status);
        self.clear_stale_inspector_lock();
    }

    /// Rebuild [`Self::expanded_nodes`] and [`Self::expansion`] from the authored
    /// [`Self::scene_nodes`], materializing any prefab instances. Cheap identity
    /// rebuild when no instances are present.
    fn rebuild_expanded(&mut self) {
        let authored = self.scene_nodes.clone();
        let project_path = self.project_path.clone();
        let mut sources = std::mem::take(&mut self.prefab_sources);
        let (expanded, expansion) = build_expansion(&authored, &project_path, &mut sources);
        self.prefab_sources = sources;
        self.expanded_nodes = expanded;
        self.expansion = expansion;
    }

    /// The expanded scene view (prefab instances materialized). Equals the
    /// authored nodes when no instances are present.
    pub fn expanded_scene_nodes(&self) -> &[SceneNode] {
        &self.expanded_nodes
    }

    fn apply_asset_state(&mut self, asset_state: &AssetState) {
        self.assets = asset_state.assets.clone();
        // Undoable asset changes (move/delete) and undo/redo replay all funnel
        // through here, so keep the browser folder valid on every path, matching
        // the non-undoable `set_assets` load path.
        self.clear_stale_asset_browser_folder();
        self.apply_selection_state(&asset_state.selection, &asset_state.viewport_status);
        self.clear_stale_inspector_lock();
    }

    fn validate_scene_graph(&self) -> Result<(), EditorStateError> {
        validate_scene_node_graph(&self.scene_nodes)
    }

    /// Dimension of the node with `id`, or [`NodeDimension::D3`] if no such node
    /// exists (callers only pass ids that resolve; the default keeps the helper
    /// total). Mirrors the engine's `transform_2d.is_some()` rule.
    fn node_dimension_for_id(&self, id: &str) -> NodeDimension {
        self.scene_nodes
            .iter()
            .find(|node| node.id == id)
            .map(SceneNode::dimension)
            .unwrap_or(NodeDimension::D3)
    }

    fn parent_for_new_node(&self) -> Result<Option<String>, EditorStateError> {
        if self.scene_nodes.is_empty() {
            return Ok(None);
        }

        if !self.selected_node_id.is_empty()
            && self
                .scene_nodes
                .iter()
                .any(|node| node.id == self.selected_node_id)
        {
            return Ok(Some(self.selected_node_id.clone()));
        }

        Ok(None)
    }

    fn root_node_ids(&self) -> Vec<String> {
        self.scene_nodes
            .iter()
            .filter(|node| node.parent_id.is_none())
            .map(|node| node.id.clone())
            .collect()
    }

    fn next_node_name(&self, base: &str) -> String {
        if !self.scene_nodes.iter().any(|node| node.name == base) {
            return base.to_string();
        }

        for suffix in 2.. {
            let candidate = format!("{base} {suffix}");
            if !self.scene_nodes.iter().any(|node| node.name == candidate) {
                return candidate;
            }
        }

        unreachable!("unbounded suffix search should always find a name")
    }

    fn next_duplicate_node_name(&self, source_name: &str) -> String {
        let base = if source_name.is_empty() {
            "Node"
        } else {
            source_name
        };
        for suffix in 0.. {
            let copy_suffix = if suffix == 0 {
                " Copy".to_string()
            } else {
                format!(" Copy {}", suffix + 1)
            };
            let Some(max_base_len) = MAX_NODE_NAME_LEN.checked_sub(copy_suffix.len()) else {
                continue;
            };
            let candidate = format!("{}{}", truncate_utf8(base, max_base_len), copy_suffix);
            if validate_scene_node_name("", &candidate).is_ok()
                && !self.scene_nodes.iter().any(|node| node.name == candidate)
            {
                return candidate;
            }
        }

        unreachable!("unbounded suffix search should always find a duplicate name")
    }

    fn next_sibling_order(&self, parent_id: Option<&str>) -> i32 {
        self.scene_nodes
            .iter()
            .filter(|node| node.parent_id.as_deref() == parent_id)
            .map(|node| node.order)
            .max()
            .unwrap_or(-1)
            + 1
    }

    fn descendant_ids(&self, root_id: &str) -> Vec<String> {
        let mut deleted_ids = vec![root_id.to_string()];
        let mut cursor = 0;
        while let Some(parent_id) = deleted_ids.get(cursor).cloned() {
            for child in self
                .scene_nodes
                .iter()
                .filter(|node| node.parent_id.as_deref() == Some(parent_id.as_str()))
            {
                if !deleted_ids.iter().any(|id| id == &child.id) {
                    deleted_ids.push(child.id.clone());
                }
            }
            cursor += 1;
        }
        deleted_ids
    }
}

#[derive(Clone, Debug, PartialEq)]
struct SceneDocumentMetadata {
    relative_path: String,
    id: Uuid,
    name: String,
    format_version: u32,
    settings: NodeSettings,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct SceneState {
    nodes: Vec<SceneNode>,
    selection: SelectionState,
    viewport_status: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct AssetState {
    assets: Vec<AssetEntry>,
    selection: SelectionState,
    viewport_status: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct CommandHistory {
    undo_stack: Vec<EditorCommand>,
    redo_stack: Vec<EditorCommand>,
}

impl CommandHistory {
    fn push(&mut self, command: EditorCommand) {
        self.undo_stack.push(command);
        self.redo_stack.clear();
    }

    fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    fn undo_label(&self) -> Option<&str> {
        self.undo_stack.last().map(EditorCommand::label)
    }

    fn redo_label(&self) -> Option<&str> {
        self.redo_stack.last().map(EditorCommand::label)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct SelectionState {
    node_id: String,
    asset_id: String,
}

impl SelectionState {
    fn empty() -> Self {
        Self::default()
    }

    fn node(node_id: String) -> Self {
        Self {
            node_id,
            asset_id: String::new(),
        }
    }

    fn asset(asset_id: String) -> Self {
        Self {
            node_id: String::new(),
            asset_id,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum EditorCommand {
    Selection {
        label: String,
        before: SelectionState,
        before_status: String,
        after: SelectionState,
        after_status: String,
    },
    Tool {
        label: String,
        before: EditorTool,
        after: EditorTool,
    },
    Scene {
        label: String,
        before: SceneState,
        after: SceneState,
    },
    Assets {
        label: String,
        before: AssetState,
        after: AssetState,
    },
    /// A project-settings file edit. The undo/redo of the *file bytes* lives in
    /// the service's settings journal (keyed off this command's `label`); the
    /// command itself carries no in-memory state because the settings inspector
    /// re-reads the file on every refresh. It exists only to record the label in
    /// the engine command history so undo/redo reach the file journal in order.
    Settings { label: String },
}

impl EditorCommand {
    fn label(&self) -> &str {
        match self {
            Self::Selection { label, .. }
            | Self::Tool { label, .. }
            | Self::Scene { label, .. }
            | Self::Assets { label, .. }
            | Self::Settings { label, .. } => label,
        }
    }

    fn undo(&self, state: &mut EditorState) {
        match self {
            Self::Selection {
                before,
                before_status,
                ..
            } => state.apply_selection_state(before, before_status),
            Self::Tool { before, .. } => {
                state.active_tool = before.clone();
            }
            Self::Scene { before, .. } => {
                state.apply_scene_state(before);
            }
            Self::Assets { before, .. } => {
                state.apply_asset_state(before);
            }
            // The file restore is the settings journal's job; the inspector
            // re-reads the file, so there is no in-memory state to roll back.
            Self::Settings { .. } => {}
        }
    }

    fn redo(&self, state: &mut EditorState) {
        match self {
            Self::Selection {
                after,
                after_status,
                ..
            } => state.apply_selection_state(after, after_status),
            Self::Tool { after, .. } => {
                state.active_tool = after.clone();
            }
            Self::Scene { after, .. } => {
                state.apply_scene_state(after);
            }
            Self::Assets { after, .. } => {
                state.apply_asset_state(after);
            }
            Self::Settings { .. } => {}
        }
    }
}

/// Read and parse `ProjectSettings/<key>.acaciadata` from `project_dir`, or
/// `None` if no project is open, the file is absent, or it fails to parse. The
/// inspector falls back to empty values in that case.
fn read_settings_table(project_dir: &Path, key: &str) -> Option<toml::Table> {
    if project_dir.as_os_str().is_empty() {
        return None;
    }
    let path = project_dir
        .join("ProjectSettings")
        .join(format!("{key}.acaciadata"));
    let text = std::fs::read_to_string(path).ok()?;
    text.parse::<toml::Table>().ok()
}

/// Split the comma-separated value of `key` (a fixed-size CSV array field) into
/// exactly `len` slot strings, padding absent slots with the empty string. A
/// missing key or non-string value yields all-empty slots.
fn settings_csv_slots(table: Option<&toml::Table>, key: &str, len: usize) -> Vec<String> {
    let csv = table
        .and_then(|table| table.get(key))
        .and_then(toml::Value::as_str)
        .unwrap_or_default();
    let mut slots: Vec<String> = if csv.is_empty() {
        Vec::new()
    } else {
        csv.split(',').map(|part| part.trim().to_string()).collect()
    };
    slots.resize_with(len, String::new);
    slots.truncate(len);
    slots
}

/// Format a settings TOML value for display in an inspector row. Scalars render
/// as their bare value; arrays render as comma-separated components (matching the
/// vec2/vec3 widget input format).
fn format_settings_value(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => text.clone(),
        toml::Value::Integer(number) => number.to_string(),
        toml::Value::Float(number) => format_f32_lossless(*number as f32),
        toml::Value::Boolean(flag) => flag.to_string(),
        toml::Value::Array(items) => items
            .iter()
            .map(format_settings_value)
            .collect::<Vec<_>>()
            .join(", "),
        other => other.to_string(),
    }
}

fn format_vec3(value: [f32; 3]) -> String {
    format!("{:.3}, {:.3}, {:.3}", value[0], value[1], value[2])
}

fn format_quat(value: [f32; 4]) -> String {
    format!(
        "{:.3}, {:.3}, {:.3}, {:.3}",
        value[0], value[1], value[2], value[3]
    )
}

fn format_vec3_lossless(value: [f32; 3]) -> String {
    format!(
        "{}, {}, {}",
        format_f32_lossless(value[0]),
        format_f32_lossless(value[1]),
        format_f32_lossless(value[2])
    )
}

fn format_quat_lossless(value: [f32; 4]) -> String {
    format!(
        "{}, {}, {}, {}",
        format_f32_lossless(value[0]),
        format_f32_lossless(value[1]),
        format_f32_lossless(value[2]),
        format_f32_lossless(value[3])
    )
}

fn format_f32_lossless(value: f32) -> String {
    value.to_string()
}

fn parse_vec3(value: &str) -> Result<[f32; 3], EditorStateError> {
    let values = parse_f32_list(value, 3)?;
    Ok([values[0], values[1], values[2]])
}

fn parse_quat(value: &str) -> Result<[f32; 4], EditorStateError> {
    let values = parse_f32_list(value, 4)?;
    Ok([values[0], values[1], values[2], values[3]])
}

fn parse_f32_list(value: &str, expected_len: usize) -> Result<Vec<f32>, EditorStateError> {
    let parts = value
        .split([',', ' '])
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>();
    if parts.len() != expected_len {
        return Err(EditorStateError::InvalidTransformInput {
            value: value.to_string(),
            message: format!("expected {expected_len} numeric values"),
        });
    }

    parts
        .into_iter()
        .map(|part| {
            part.parse::<f32>()
                .map_err(|err| EditorStateError::InvalidTransformInput {
                    value: value.to_string(),
                    message: err.to_string(),
                })
        })
        .collect()
}

/// Per-field section routing: `(fold_key, title, component, kind, removable)`.
fn section_descriptor(field: &InspectorField) -> (String, String, String, SectionKind, bool) {
    if field.is_script {
        (
            format!("script:{}", field.component),
            field.group.clone(),
            field.component.clone(),
            SectionKind::Script,
            true,
        )
    } else if field.component.is_empty() {
        if field.group == "Node" {
            (
                "Node".to_string(),
                "Node".to_string(),
                String::new(),
                SectionKind::Intrinsic,
                false,
            )
        } else if field.group == "Transform" {
            (
                "Transform".to_string(),
                "Transform".to_string(),
                String::new(),
                SectionKind::Transform,
                false,
            )
        } else {
            (
                field.group.clone(),
                field.group.clone(),
                String::new(),
                SectionKind::Intrinsic,
                false,
            )
        }
    } else {
        (
            field.component.clone(),
            field.group.clone(),
            field.component.clone(),
            SectionKind::Component,
            true,
        )
    }
}

/// Group an ordered flat row list into contiguous collapsible sections.
fn group_fields_into_sections(
    fields: Vec<InspectorField>,
    collapsed: &HashSet<String>,
) -> Vec<InspectorSection> {
    let mut sections: Vec<InspectorSection> = Vec::new();
    for field in fields {
        let (fold_key, title, component, kind, is_removable) = section_descriptor(&field);
        let overridden = field.is_overridden;
        match sections.last_mut() {
            Some(section) if section.fold_key == fold_key => {
                section.is_modified |= overridden;
                section.fields.push(field);
            }
            _ => sections.push(InspectorSection {
                title,
                component,
                collapsed: collapsed.contains(&fold_key),
                fold_key,
                kind,
                fields: vec![field],
                is_modified: overridden,
                is_removable,
                enabled: true,
            }),
        }
    }
    sections
}

/// Derive a display name for a new node-asset instance from its source path
/// (file stem), falling back to "NodeAsset".
fn node_asset_instance_name(node_asset_path: &str) -> String {
    let trimmed = strip_instance_scheme(node_asset_path);
    Path::new(&trimmed)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("NodeAsset")
        .to_string()
}

/// Get or replace `parent[key]` with a table, returning a mutable reference.
fn ensure_table<'a>(parent: &'a mut toml::Table, key: &str) -> &'a mut toml::Table {
    let entry = parent
        .entry(key.to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    if !entry.is_table() {
        *entry = toml::Value::Table(toml::Table::new());
    }
    entry.as_table_mut().expect("entry coerced to table")
}

/// Navigate to (creating) the `components` table for `node_key` inside an
/// instance `overrides` delta (`"self"` => root level, else `nodes.<uuid>`).
fn override_components_table<'a>(
    overrides: &'a mut toml::Table,
    node_key: &str,
) -> &'a mut toml::Table {
    if node_key == "self" {
        ensure_table(overrides, "components")
    } else {
        let nodes = ensure_table(overrides, "nodes");
        let node = ensure_table(nodes, node_key);
        ensure_table(node, "components")
    }
}

fn set_override_field(
    overrides: &mut toml::Table,
    node_key: &str,
    component: &str,
    field: &str,
    value: toml::Value,
) {
    let components = override_components_table(overrides, node_key);
    let component_table = ensure_table(components, component);
    component_table.insert(field.to_string(), value);
}

fn remove_override_field(
    overrides: &mut toml::Table,
    node_key: &str,
    component: &str,
    field: &str,
) {
    let components = if node_key == "self" {
        overrides
            .get_mut("components")
            .and_then(toml::Value::as_table_mut)
    } else {
        overrides
            .get_mut("nodes")
            .and_then(toml::Value::as_table_mut)
            .and_then(|nodes| nodes.get_mut(node_key))
            .and_then(toml::Value::as_table_mut)
            .and_then(|node| node.get_mut("components"))
            .and_then(toml::Value::as_table_mut)
    };
    if let Some(components) = components {
        if let Some(component_table) = components
            .get_mut(component)
            .and_then(toml::Value::as_table_mut)
        {
            component_table.remove(field);
            if component_table.is_empty() {
                components.remove(component);
            }
        }
    }
}

/// Drop empty `components` / `nodes.<uuid>` / `nodes` containers so the saved
/// delta stays minimal.
fn prune_overrides(overrides: &mut toml::Table) {
    if overrides
        .get("components")
        .and_then(toml::Value::as_table)
        .is_some_and(toml::Table::is_empty)
    {
        overrides.remove("components");
    }
    if let Some(nodes) = overrides
        .get_mut("nodes")
        .and_then(toml::Value::as_table_mut)
    {
        nodes.retain(|_, value| {
            let Some(node) = value.as_table_mut() else {
                return true;
            };
            if node
                .get("components")
                .and_then(toml::Value::as_table)
                .is_some_and(toml::Table::is_empty)
            {
                node.remove("components");
            }
            !node.is_empty()
        });
        if nodes.is_empty() {
            overrides.remove("nodes");
        }
    }
}

fn ensure_component_table<'a>(components: &'a mut toml::Table, name: &str) -> &'a mut toml::Table {
    let entry = components
        .entry(name.to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    if !entry.is_table() {
        *entry = toml::Value::Table(toml::Table::new());
    }
    entry
        .as_table_mut()
        .expect("component entry was just ensured to be a table")
}

fn editor_metadata_bool(components: &toml::Table, field: &str) -> Option<bool> {
    components
        .get(EDITOR_METADATA_COMPONENT)
        .and_then(toml::Value::as_table)
        .and_then(|table| table.get(field))
        .and_then(toml::Value::as_bool)
}

fn set_editor_metadata_bool(components: &mut toml::Table, field: &str, value: bool) {
    let table = ensure_component_table(components, EDITOR_METADATA_COMPONENT);
    table.insert(field.to_string(), toml::Value::Boolean(value));
}

fn component_default_table(descriptor: &ComponentDescriptor) -> toml::Table {
    let mut table = toml::Table::new();
    for field in &descriptor.fields {
        if !field.visibility.serializable {
            continue;
        }

        let value = field
            .default_value
            .as_ref()
            .and_then(|value| descriptor_value_to_toml(&value.0))
            .or_else(|| field_type_default_toml(&field.ty));
        if let Some(value) = value {
            table.insert(field.name.clone(), value);
        }
    }
    table
}

fn descriptor_value_to_toml(value: &serde_json::Value) -> Option<toml::Value> {
    match value {
        serde_json::Value::Null => None,
        serde_json::Value::Bool(value) => Some(toml::Value::Boolean(*value)),
        serde_json::Value::Number(value) => value
            .as_i64()
            .map(toml::Value::Integer)
            .or_else(|| value.as_f64().map(toml::Value::Float)),
        serde_json::Value::String(value) => Some(toml::Value::String(value.clone())),
        serde_json::Value::Array(values) => Some(toml::Value::Array(
            values.iter().filter_map(descriptor_value_to_toml).collect(),
        )),
        serde_json::Value::Object(values) => {
            let mut table = toml::Table::new();
            for (key, value) in values {
                if let Some(value) = descriptor_value_to_toml(value) {
                    table.insert(key.clone(), value);
                }
            }
            Some(toml::Value::Table(table))
        }
    }
}

fn field_type_default_toml(ty: &FieldType) -> Option<toml::Value> {
    match ty {
        FieldType::Bool => Some(toml::Value::Boolean(false)),
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => {
            Some(toml::Value::Integer(0))
        }
        FieldType::F32 | FieldType::F64 => Some(toml::Value::Float(0.0)),
        FieldType::String => Some(toml::Value::String(String::new())),
        FieldType::Vec2 => Some(toml::Value::Array(vec![
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
        ])),
        FieldType::Vec3 => Some(toml::Value::Array(vec![
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
        ])),
        FieldType::Vec4 => Some(toml::Value::Array(vec![
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
        ])),
        FieldType::Quat => Some(toml::Value::Array(vec![
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
            toml::Value::Float(1.0),
        ])),
        FieldType::Color => Some(toml::Value::Array(vec![
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
            toml::Value::Float(1.0),
        ])),
        FieldType::Enum { variants } => variants
            .first()
            .cloned()
            .map(toml::Value::String)
            .or_else(|| Some(toml::Value::String(String::new()))),
        FieldType::AssetRef { .. } | FieldType::EntityRef => {
            Some(toml::Value::String(String::new()))
        }
        FieldType::Table { fields } => {
            let mut table = toml::Table::new();
            for field in fields {
                if !field.visibility.serializable {
                    continue;
                }
                let value = field
                    .default_value
                    .as_ref()
                    .and_then(|value| descriptor_value_to_toml(&value.0))
                    .or_else(|| field_type_default_toml(&field.ty));
                if let Some(value) = value {
                    table.insert(field.name.clone(), value);
                }
            }
            Some(toml::Value::Table(table))
        }
        FieldType::Array { .. } => Some(toml::Value::Array(Vec::new())),
        FieldType::Bytes | FieldType::Custom { .. } => None,
    }
}

fn normalized_labels(labels: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut labels = labels
        .into_iter()
        .map(|label| label.trim().to_string())
        .filter(|label| !label.is_empty())
        .collect::<Vec<_>>();
    labels.sort();
    labels.dedup();
    labels
}

fn invalid_component_input(
    component: &str,
    field: &str,
    value: &str,
    message: impl Into<String>,
) -> EditorStateError {
    EditorStateError::InvalidComponentInput {
        component: component.to_string(),
        field: field.to_string(),
        value: value.to_string(),
        message: message.into(),
    }
}

/// Derive a scene's display name from its project-relative path: the file stem
/// (last path segment with any `.acacia` extension stripped).
fn scene_name_from_path(path: &str) -> String {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    file.strip_suffix(".acacia").unwrap_or(file).to_string()
}

/// One segment of a component field path: a named struct field or an array
/// index. Lets the inspector address values nested inside `Table`/`Array`
/// fields (e.g. `waypoints[2].speed`).
#[derive(Debug, Clone, PartialEq)]
enum FieldPathSeg {
    Key(String),
    Index(usize),
}

/// Parse a component field path such as `waypoints[2].speed` into segments. A
/// bare leading name is the component field (key); `[n]` indexes an array; `.x`
/// descends into a nested struct field. Returns `None` on malformed syntax or a
/// path that does not begin with a field name.
fn parse_field_path(path: &str) -> Option<Vec<FieldPathSeg>> {
    let bytes = path.as_bytes();
    let n = bytes.len();
    let mut segs = Vec::new();
    let mut i = 0;
    let mut expect_key = true;
    while i < n {
        match bytes[i] {
            b'[' => {
                let start = i + 1;
                let mut j = start;
                while j < n && bytes[j] != b']' {
                    j += 1;
                }
                if j >= n {
                    return None;
                }
                let idx: usize = path.get(start..j)?.trim().parse().ok()?;
                segs.push(FieldPathSeg::Index(idx));
                i = j + 1;
                expect_key = false;
            }
            b'.' => {
                if expect_key {
                    return None;
                }
                i += 1;
                expect_key = true;
            }
            _ => {
                let start = i;
                while i < n && bytes[i] != b'.' && bytes[i] != b'[' {
                    i += 1;
                }
                if i == start {
                    return None;
                }
                segs.push(FieldPathSeg::Key(path[start..i].to_string()));
                expect_key = false;
            }
        }
    }
    // A dangling `expect_key` means an empty path or a trailing '.' (e.g. `a.`).
    if expect_key {
        return None;
    }
    match segs.first() {
        Some(FieldPathSeg::Key(_)) => Some(segs),
        _ => None,
    }
}

/// Walk a field's declared [`FieldType`] alongside the trailing path segments to
/// find the leaf value's type, so nested edits parse against the right type.
/// `None` if the path does not match the type's shape.
fn resolve_leaf_type<'a>(mut ty: &'a FieldType, segs: &[FieldPathSeg]) -> Option<&'a FieldType> {
    for seg in segs {
        match (seg, ty) {
            (FieldPathSeg::Key(key), FieldType::Table { fields }) => {
                ty = &fields.iter().find(|field| &field.name == key)?.ty;
            }
            (FieldPathSeg::Index(_), FieldType::Array { element }) => {
                ty = element;
            }
            _ => return None,
        }
    }
    Some(ty)
}

/// Set the leaf at `segs` within a component's TOML table to `leaf`. `segs[0]`
/// keys into `table`; deeper segments traverse existing nested tables/arrays
/// (intermediate containers must already exist). Returns a human-readable error
/// on a type/shape mismatch.
fn set_field_path_value(
    table: &mut toml::Table,
    segs: &[FieldPathSeg],
    leaf: toml::Value,
) -> Result<(), String> {
    let FieldPathSeg::Key(top) = &segs[0] else {
        return Err("path must start with a field name".to_string());
    };
    if segs.len() == 1 {
        table.insert(top.clone(), leaf);
        return Ok(());
    }
    let entry = table
        .get_mut(top)
        .ok_or_else(|| format!("field '{top}' is not set on this node yet"))?;
    set_value_path(entry, &segs[1..], leaf)
}

fn set_value_path(
    value: &mut toml::Value,
    segs: &[FieldPathSeg],
    leaf: toml::Value,
) -> Result<(), String> {
    match segs.split_first() {
        None => {
            *value = leaf;
            Ok(())
        }
        Some((FieldPathSeg::Key(key), rest)) => {
            let table = value
                .as_table_mut()
                .ok_or_else(|| format!("expected a table at '{key}'"))?;
            let entry = table
                .get_mut(key)
                .ok_or_else(|| format!("missing key '{key}' in path"))?;
            set_value_path(entry, rest, leaf)
        }
        Some((FieldPathSeg::Index(idx), rest)) => {
            let array = value
                .as_array_mut()
                .ok_or_else(|| format!("expected an array at index {idx}"))?;
            let entry = array
                .get_mut(*idx)
                .ok_or_else(|| format!("array index {idx} is out of bounds"))?;
            set_value_path(entry, rest, leaf)
        }
    }
}

/// An in-place edit to an array field inside a component (inspector array UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentArrayOp {
    /// Append a default-valued element.
    Insert,
    /// Remove the element at this index.
    Remove(usize),
    /// Move the element from one index to another.
    Move { from: usize, to: usize },
}

/// Build a default TOML value for a field type, used when appending a new array
/// element in the inspector.
fn default_toml_for_type(ty: &FieldType) -> toml::Value {
    match ty {
        FieldType::Bool => toml::Value::Boolean(false),
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => {
            toml::Value::Integer(0)
        }
        FieldType::F32 | FieldType::F64 => toml::Value::Float(0.0),
        FieldType::String | FieldType::AssetRef { .. } | FieldType::EntityRef => {
            toml::Value::String(String::new())
        }
        FieldType::Enum { variants } => {
            toml::Value::String(variants.first().cloned().unwrap_or_default())
        }
        FieldType::Vec2 => toml::Value::Array(vec![toml::Value::Float(0.0); 2]),
        FieldType::Vec3 => toml::Value::Array(vec![toml::Value::Float(0.0); 3]),
        FieldType::Vec4 | FieldType::Quat | FieldType::Color => {
            toml::Value::Array(vec![toml::Value::Float(0.0); 4])
        }
        FieldType::Table { fields } => {
            let mut table = toml::Table::new();
            for field in fields {
                table.insert(field.name.clone(), default_toml_for_type(&field.ty));
            }
            toml::Value::Table(table)
        }
        FieldType::Array { .. } => toml::Value::Array(Vec::new()),
        FieldType::Bytes | FieldType::Custom { .. } => toml::Value::String(String::new()),
    }
}

/// Resolve a mutable reference to the TOML value at `segs` (relative to a value).
fn value_at_path_mut<'a>(
    value: &'a mut toml::Value,
    segs: &[FieldPathSeg],
) -> Result<&'a mut toml::Value, String> {
    match segs.split_first() {
        None => Ok(value),
        Some((FieldPathSeg::Key(key), rest)) => {
            let entry = value
                .as_table_mut()
                .ok_or_else(|| format!("expected a table at '{key}'"))?
                .get_mut(key)
                .ok_or_else(|| format!("missing key '{key}' in path"))?;
            value_at_path_mut(entry, rest)
        }
        Some((FieldPathSeg::Index(idx), rest)) => {
            let entry = value
                .as_array_mut()
                .ok_or_else(|| format!("expected an array at index {idx}"))?
                .get_mut(*idx)
                .ok_or_else(|| format!("array index {idx} is out of bounds"))?;
            value_at_path_mut(entry, rest)
        }
    }
}

/// Resolve a mutable reference to the TOML array a component field path points
/// to (`segs[0]` keys into the component table).
fn array_at_path<'a>(
    table: &'a mut toml::Table,
    segs: &[FieldPathSeg],
) -> Result<&'a mut Vec<toml::Value>, String> {
    let FieldPathSeg::Key(top) = &segs[0] else {
        return Err("path must start with a field name".to_string());
    };
    let entry = table
        .get_mut(top)
        .ok_or_else(|| format!("field '{top}' is not set on this node yet"))?;
    let value = value_at_path_mut(entry, &segs[1..])?;
    value
        .as_array_mut()
        .ok_or_else(|| "field path does not point to an array".to_string())
}

pub(crate) fn parse_component_field_value(
    ty: &FieldType,
    value: &str,
    component: &str,
    field: &str,
) -> Result<toml::Value, EditorStateError> {
    match ty {
        FieldType::Bool => match value.trim() {
            "true" => Ok(toml::Value::Boolean(true)),
            "false" => Ok(toml::Value::Boolean(false)),
            _ => Err(invalid_component_input(
                component,
                field,
                value,
                "expected 'true' or 'false'",
            )),
        },
        FieldType::I32 | FieldType::I64 => value
            .trim()
            .parse::<i64>()
            .map(toml::Value::Integer)
            .map_err(|err| invalid_component_input(component, field, value, err.to_string())),
        FieldType::U32 | FieldType::U64 => {
            let parsed = value
                .trim()
                .parse::<u64>()
                .map_err(|err| invalid_component_input(component, field, value, err.to_string()))?;
            let signed = i64::try_from(parsed).map_err(|_| {
                invalid_component_input(
                    component,
                    field,
                    value,
                    "value exceeds supported integer range",
                )
            })?;
            Ok(toml::Value::Integer(signed))
        }
        FieldType::F32 | FieldType::F64 => value
            .trim()
            .parse::<f64>()
            .map(toml::Value::Float)
            .map_err(|err| invalid_component_input(component, field, value, err.to_string())),
        FieldType::String => Ok(toml::Value::String(value.to_string())),
        FieldType::Vec2 => parse_float_array(value, 2)
            .map(toml::Value::Array)
            .map_err(|message| invalid_component_input(component, field, value, message)),
        FieldType::Vec3 => parse_float_array(value, 3)
            .map(toml::Value::Array)
            .map_err(|message| invalid_component_input(component, field, value, message)),
        FieldType::Vec4 | FieldType::Quat => parse_float_array(value, 4)
            .map(toml::Value::Array)
            .map_err(|message| invalid_component_input(component, field, value, message)),
        FieldType::Color => {
            let parts = value
                .split([',', ' '])
                .filter(|part| !part.trim().is_empty())
                .collect::<Vec<_>>();
            if parts.len() != 3 && parts.len() != 4 {
                return Err(invalid_component_input(
                    component,
                    field,
                    value,
                    "expected 3 or 4 numeric color components",
                ));
            }
            let mut items = Vec::with_capacity(parts.len());
            for part in parts {
                let parsed = part.trim().parse::<f64>().map_err(|_| {
                    invalid_component_input(
                        component,
                        field,
                        value,
                        "expected 3 or 4 numeric color components",
                    )
                })?;
                items.push(toml::Value::Float(parsed));
            }
            Ok(toml::Value::Array(items))
        }
        FieldType::Enum { variants } => {
            let trimmed = value.trim();
            if variants.iter().any(|variant| variant == trimmed) {
                Ok(toml::Value::String(trimmed.to_string()))
            } else {
                Err(invalid_component_input(
                    component,
                    field,
                    value,
                    format!("expected one of: {}", variants.join(", ")),
                ))
            }
        }
        FieldType::AssetRef { .. } | FieldType::EntityRef => {
            Ok(toml::Value::String(value.trim().to_string()))
        }
        FieldType::Table { .. }
        | FieldType::Array { .. }
        | FieldType::Bytes
        | FieldType::Custom { .. } => Err(invalid_component_input(
            component,
            field,
            value,
            "this field type cannot be edited inline yet",
        )),
    }
}

fn parse_float_array(value: &str, n: usize) -> Result<Vec<toml::Value>, String> {
    let parts = value
        .split([',', ' '])
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>();
    if parts.len() != n {
        return Err(format!("expected {n} numeric values"));
    }

    let mut items = Vec::with_capacity(n);
    for part in parts {
        let parsed = part.trim().parse::<f64>().map_err(|err| err.to_string())?;
        items.push(toml::Value::Float(parsed));
    }
    Ok(items)
}

fn invalid_script_field_value(
    script: &str,
    field: &str,
    value: &str,
    message: impl Into<String>,
) -> EditorStateError {
    EditorStateError::InvalidScriptFieldValue {
        script: script.to_string(),
        field: field.to_string(),
        value: value.to_string(),
        message: message.into(),
    }
}

/// Coerce an inline-edited string into a TOML value that matches `existing`'s
/// type. Scripts have no descriptor, so the previously serialized value is the
/// schema: the edit must round-trip to the same base type. Integer arrays stay
/// integer arrays (we never widen them to floats), and string fields keep the
/// raw text untrimmed. Read-only kinds (string/mixed arrays, tables, datetimes)
/// reject the edit because the inspector renders them non-editable.
fn parse_script_field_value(
    existing: &toml::Value,
    value: &str,
    script: &str,
    field: &str,
) -> Result<toml::Value, EditorStateError> {
    match existing {
        toml::Value::Boolean(_) => match value.trim().to_ascii_lowercase().as_str() {
            "true" => Ok(toml::Value::Boolean(true)),
            "false" => Ok(toml::Value::Boolean(false)),
            _ => Err(invalid_script_field_value(
                script,
                field,
                value,
                "expected 'true' or 'false'",
            )),
        },
        toml::Value::Integer(_) => value
            .trim()
            .parse::<i64>()
            .map(toml::Value::Integer)
            .map_err(|err| invalid_script_field_value(script, field, value, err.to_string())),
        toml::Value::Float(_) => value
            .trim()
            .parse::<f64>()
            .map(toml::Value::Float)
            .map_err(|err| invalid_script_field_value(script, field, value, err.to_string())),
        toml::Value::String(_) => Ok(toml::Value::String(value.to_string())),
        // Editability must match the renderer: only a homogeneous, non-empty
        // numeric array is editable, and `is_numeric_array` is the single source
        // of truth for that. Within it, integer arrays stay integer.
        toml::Value::Array(items) if is_numeric_array(items) => {
            if items.iter().all(toml::Value::is_integer) {
                parse_script_int_array(value, script, field)
            } else {
                parse_script_float_array(value, script, field)
            }
        }
        toml::Value::Array(_) | toml::Value::Table(_) | toml::Value::Datetime(_) => {
            Err(invalid_script_field_value(
                script,
                field,
                value,
                "this script field type cannot be edited inline",
            ))
        }
    }
}

fn parse_script_int_array(
    value: &str,
    script: &str,
    field: &str,
) -> Result<toml::Value, EditorStateError> {
    let mut items = Vec::new();
    for part in value
        .split([',', ' '])
        .filter(|part| !part.trim().is_empty())
    {
        let parsed = part
            .trim()
            .parse::<i64>()
            .map_err(|err| invalid_script_field_value(script, field, value, err.to_string()))?;
        items.push(toml::Value::Integer(parsed));
    }
    Ok(toml::Value::Array(items))
}

fn parse_script_float_array(
    value: &str,
    script: &str,
    field: &str,
) -> Result<toml::Value, EditorStateError> {
    let mut items = Vec::new();
    for part in value
        .split([',', ' '])
        .filter(|part| !part.trim().is_empty())
    {
        let parsed = part
            .trim()
            .parse::<f64>()
            .map_err(|err| invalid_script_field_value(script, field, value, err.to_string()))?;
        items.push(toml::Value::Float(parsed));
    }
    Ok(toml::Value::Array(items))
}

fn format_component_field(
    ty: &FieldType,
    stored: Option<&toml::Value>,
    default: Option<&DescriptorValue>,
) -> String {
    if let Some(value) = stored {
        format_component_toml(ty, value)
    } else if let Some(default) = default {
        format_component_json(ty, &default.0)
    } else {
        String::new()
    }
}

pub(crate) fn format_component_toml(ty: &FieldType, value: &toml::Value) -> String {
    match ty {
        FieldType::Vec2
        | FieldType::Vec3
        | FieldType::Vec4
        | FieldType::Quat
        | FieldType::Color => match value.as_array() {
            Some(items) => items
                .iter()
                .map(scalar_toml_string)
                .collect::<Vec<_>>()
                .join(", "),
            None => scalar_toml_string(value),
        },
        _ => scalar_toml_string(value),
    }
}

fn scalar_toml_string(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => text.clone(),
        toml::Value::Integer(number) => number.to_string(),
        toml::Value::Float(number) => number.to_string(),
        toml::Value::Boolean(flag) => flag.to_string(),
        other => other.to_string(),
    }
}

fn format_component_json(ty: &FieldType, value: &serde_json::Value) -> String {
    match ty {
        FieldType::Vec2
        | FieldType::Vec3
        | FieldType::Vec4
        | FieldType::Quat
        | FieldType::Color => match value.as_array() {
            Some(items) => items
                .iter()
                .map(scalar_json_string)
                .collect::<Vec<_>>()
                .join(", "),
            None => scalar_json_string(value),
        },
        _ => scalar_json_string(value),
    }
}

fn scalar_json_string(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Number(number) => number.to_string(),
        serde_json::Value::Bool(flag) => flag.to_string(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Resolves prefab `instance` paths to `NodeFile`s for the editor. Consults an
/// in-memory cache first (also used by tests to inject prefabs), then reads from
/// the project directory. Strips any `scheme://` prefix and treats the rest as
/// project-relative.
struct EditorResolver<'a> {
    project_path: &'a str,
    cache: &'a mut HashMap<String, NodeFile>,
}

impl PrefabResolver for EditorResolver<'_> {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        if let Some(existing) = self.cache.get(source_path) {
            return Ok(existing.clone());
        }
        if self.project_path.is_empty() {
            return Err(NodeError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("no open project to resolve prefab '{source_path}'"),
            )));
        }
        let relative = strip_instance_scheme(source_path);
        let path = Path::new(self.project_path).join(relative);
        let content = std::fs::read_to_string(&path).map_err(NodeError::Io)?;
        let node_file: NodeFile = toml::from_str(&content)?;
        self.cache
            .insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}

fn strip_instance_scheme(path: &str) -> String {
    path.split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(path)
        .trim_start_matches('/')
        .to_string()
}

/// Expand any prefab-instance nodes in `authored` into a flat node view and the
/// per-expanded-node override provenance. Plain nodes pass through unchanged.
/// A node whose prefab cannot be resolved or expanded is left as an unexpanded
/// instance node (no override tracking) so the editor never fails to display it.
fn build_expansion(
    authored: &[SceneNode],
    project_path: &str,
    cache: &mut HashMap<String, NodeFile>,
) -> (Vec<SceneNode>, HashMap<String, ExpansionMeta>) {
    if authored.iter().all(|node| node.instance.is_none()) {
        return (authored.to_vec(), HashMap::new());
    }

    let mut expanded = Vec::with_capacity(authored.len());
    let mut expansion = HashMap::new();

    for node in authored {
        let Some(path) = node.instance.clone() else {
            expanded.push(node.clone());
            continue;
        };
        let Ok(node_data) = node.to_node_data() else {
            expanded.push(node.clone());
            continue;
        };
        let prefab = {
            let mut resolver = EditorResolver {
                project_path,
                cache: &mut *cache,
            };
            match resolver.resolve(&path) {
                Ok(prefab) => prefab,
                Err(_) => {
                    expanded.push(node.clone());
                    continue;
                }
            }
        };
        let subtree = {
            let mut resolver = EditorResolver {
                project_path,
                cache: &mut *cache,
            };
            let mut guard = HashSet::new();
            match expand_instance(&node_data, &prefab, &mut resolver, &mut guard) {
                Ok(subtree) => subtree,
                Err(_) => {
                    expanded.push(node.clone());
                    continue;
                }
            }
        };
        for member in &subtree.meta {
            let baseline = cache
                .get(&member.source_path)
                .and_then(|file| file.nodes.iter().find(|n| n.id == member.prefab_node_id))
                .map(|n| n.components.clone())
                .unwrap_or_default();
            let is_root = member.expanded_id == node_data.id;
            expansion.insert(
                member.expanded_id.to_string(),
                ExpansionMeta {
                    instance_root_id: node.id.clone(),
                    prefab_node_key: if is_root {
                        "self".to_string()
                    } else {
                        member.prefab_node_id.to_string()
                    },
                    prefab_baseline_components: baseline,
                    prefab_path: path.clone(),
                },
            );
        }
        for expanded_node in subtree.nodes {
            expanded.push(SceneNode::from_node_data(expanded_node));
        }
    }

    (expanded, expansion)
}

fn raw_component_rows(component_name: &str, value: &toml::Value) -> Vec<InspectorField> {
    fn raw_component_field(component_name: &str, name: &str, value: String) -> InspectorField {
        let mut field = InspectorField::new(component_name, name, value);
        field.component = component_name.to_string();
        field
    }

    match value.as_table() {
        Some(table) if !table.is_empty() => table
            .iter()
            .map(|(key, entry)| {
                raw_component_field(component_name, key.as_str(), scalar_toml_string(entry))
            })
            .collect(),
        _ => vec![raw_component_field(
            component_name,
            component_name,
            scalar_toml_string(value),
        )],
    }
}

/// Pick the inspector editor widget and editability for a serialized script
/// field, inferred from the TOML value's base type. Scripts carry no descriptor,
/// so the type is the only signal we have. Scalars (bool/number/string) and
/// homogeneous numeric arrays are editable inline; empty, string, mixed, or
/// nested values render as read-only "none" rows. Script rows never use the
/// "enum"/"color"/"asset"/"node" widgets, so the returned kind is limited to
/// scalar text/bool/vector rows or read-only "none".
fn editor_kind_for_script_value(value: &toml::Value) -> (&'static str, bool) {
    match value {
        toml::Value::Boolean(_) => ("bool", true),
        toml::Value::Integer(_) | toml::Value::Float(_) => ("text", true),
        toml::Value::String(_) => ("text", true),
        toml::Value::Array(items) if is_numeric_array(items) && items.len() == 2 => ("vec2", true),
        toml::Value::Array(items) if is_numeric_array(items) && items.len() == 3 => ("vec3", true),
        toml::Value::Array(items) if is_numeric_array(items) && items.len() == 4 => ("vec4", true),
        toml::Value::Array(items) if is_numeric_array(items) => ("text", true),
        toml::Value::Array(_) | toml::Value::Table(_) | toml::Value::Datetime(_) => ("none", false),
    }
}

/// Whether every element of a TOML array is numeric and the array shares a
/// single numeric type: all integers or all floats. Empty and mixed arrays
/// return false, which keeps them read-only.
fn is_numeric_array(items: &[toml::Value]) -> bool {
    if items.is_empty() {
        return false;
    }
    items.iter().all(|item| item.is_integer()) || items.iter().all(|item| item.is_float())
}

/// Render a serialized script field value for the inspector. Scalars use the
/// shared scalar formatter; arrays join their elements with ", " (numeric arrays
/// are editable, string/mixed arrays are shown read-only); tables collapse to a
/// field-count summary because nested script tables are not editable inline.
fn format_script_field(value: &toml::Value) -> String {
    match value {
        toml::Value::Array(items) => items
            .iter()
            .map(scalar_toml_string)
            .collect::<Vec<_>>()
            .join(", "),
        toml::Value::Table(table) => format!("{{{} fields}}", table.len()),
        other => scalar_toml_string(other),
    }
}

fn normalize_script_name(value: &str) -> Result<String, EditorStateError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(EditorStateError::InvalidScriptName(value.to_string()));
    }

    for part in value.split('.') {
        if !is_csharp_identifier(part) {
            return Err(EditorStateError::InvalidScriptName(value.to_string()));
        }
    }

    Ok(value.to_string())
}

fn attached_script_key(node: &SceneNode, script_name: &str) -> Option<String> {
    if node.scripts.contains_key(script_name) {
        return Some(script_name.to_string());
    }
    let short = script_name.rsplit('.').next().unwrap_or(script_name);
    node.scripts.contains_key(short).then(|| short.to_string())
}

fn is_csharp_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first == '_' || first.is_ascii_alphabetic()) {
        return false;
    }

    chars.all(|value| value == '_' || value.is_ascii_alphanumeric())
}

fn validate_scene_node_graph(nodes: &[SceneNode]) -> Result<(), EditorStateError> {
    let mut ids = HashSet::new();
    for node in nodes {
        if !ids.insert(node.id.as_str()) {
            return Err(EditorStateError::DuplicateNodeId(node.id.clone()));
        }
    }

    let root_count = nodes.iter().filter(|node| node.parent_id.is_none()).count();
    if root_count == 0 {
        return Err(EditorStateError::InvalidRootCount(root_count));
    }

    for node in nodes {
        validate_scene_node_name(&node.id, &node.name)?;
        validate_scene_node_transform(node)?;
        if let Some(parent_id) = &node.parent_id {
            if !ids.contains(parent_id.as_str()) {
                return Err(EditorStateError::MissingParent {
                    node_id: node.id.clone(),
                    parent_id: parent_id.clone(),
                });
            }
        }
    }

    let parent_by_id = nodes
        .iter()
        .map(|node| (node.id.as_str(), node.parent_id.as_deref()))
        .collect::<HashMap<_, _>>();
    for node in nodes {
        let mut visited = HashSet::new();
        let mut cursor = Some(node.id.as_str());
        while let Some(node_id) = cursor {
            if !visited.insert(node_id) {
                return Err(EditorStateError::CyclicHierarchy(node.id.clone()));
            }
            cursor = parent_by_id.get(node_id).and_then(|parent| *parent);
        }
    }

    Ok(())
}

fn validate_scene_node_name(node_id: &str, name: &str) -> Result<(), EditorStateError> {
    if name.is_empty() {
        return Ok(());
    }

    if name == "." || name == ".." {
        return Err(EditorStateError::InvalidNodeName {
            node_id: node_id.to_string(),
            message: "name cannot be '.' or '..'".to_string(),
        });
    }

    if name.chars().any(char::is_control) {
        return Err(EditorStateError::InvalidNodeName {
            node_id: node_id.to_string(),
            message: "name cannot contain control characters".to_string(),
        });
    }

    const DISALLOWED_NAME_CHARS: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
    if name.chars().any(|c| DISALLOWED_NAME_CHARS.contains(&c)) {
        return Err(EditorStateError::InvalidNodeName {
            node_id: node_id.to_string(),
            message: "name contains a reserved character".to_string(),
        });
    }

    if name.len() > MAX_NODE_NAME_LEN {
        return Err(EditorStateError::InvalidNodeName {
            node_id: node_id.to_string(),
            message: format!("name cannot exceed {MAX_NODE_NAME_LEN} bytes"),
        });
    }

    Ok(())
}

/// Project a 3D transform onto the 2D plane for a node being created under a 2D
/// parent. Position maps x/y (z dropped), scale maps x/y, and rotation takes the
/// Z-axis angle of the quaternion (`2 * atan2(qz, qw)` for a pure-Z rotation),
/// matching the engine's planar convention. Most callers pass identity, but
/// host/live-control may supply an explicit transform that should still land.
fn transform_2d_from_transform_3d(
    position: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
) -> Transform2DData {
    let [_qx, _qy, qz, qw] = rotation;
    Transform2DData {
        position: [position[0], position[1]],
        rotation: 2.0 * qz.atan2(qw),
        scale: [scale[0], scale[1]],
    }
}

fn validate_scene_node_transform(node: &SceneNode) -> Result<(), EditorStateError> {
    const MIN_QUAT_LENGTH_SQUARED: f32 = 1.0e-12;

    validate_finite_vec(&node.id, "position", &node.position)?;
    validate_finite_vec(&node.id, "rotation", &node.rotation)?;
    validate_finite_vec(&node.id, "scale", &node.scale)?;

    let length_squared = node.rotation.iter().map(|value| value * value).sum::<f32>();
    if length_squared <= MIN_QUAT_LENGTH_SQUARED {
        return Err(EditorStateError::InvalidTransform {
            node_id: node.id.clone(),
            message: "rotation quaternion must have non-zero length".to_string(),
        });
    }

    Ok(())
}

fn validate_finite_vec<const N: usize>(
    node_id: &str,
    field: &str,
    values: &[f32; N],
) -> Result<(), EditorStateError> {
    for (index, value) in values.iter().enumerate() {
        if !value.is_finite() {
            return Err(EditorStateError::InvalidTransform {
                node_id: node_id.to_string(),
                message: format!("{field}[{index}] must be finite, got {value}"),
            });
        }
    }

    Ok(())
}

fn truncate_utf8(value: &str, max_bytes: usize) -> &str {
    if value.len() <= max_bytes {
        return value;
    }

    let mut boundary = max_bytes;
    while !value.is_char_boundary(boundary) {
        boundary -= 1;
    }
    &value[..boundary]
}

#[cfg(test)]
mod tests {
    use super::*;

    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, DescriptorKey, FieldDescriptor,
    };

    fn attach_scene_document(state: &mut EditorState) {
        let header = NodeHeader {
            id: Uuid::new_v4(),
            name: "main".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        };
        state.set_scene_document("assets/scenes/main.acacia", &header);
    }

    fn audio_listener_manifest() -> DescriptorManifest {
        let mut descriptor = ComponentDescriptor::new(
            DescriptorKey::new("acacia.audio.AudioListener").unwrap(),
            "AudioListener",
            "Audio Listener",
            ComponentCategory::Audio,
            ComponentClassification::authoring(),
        );
        descriptor
            .fields
            .push(FieldDescriptor::new("volume", "Volume", FieldType::F32));
        descriptor
            .fields
            .push(FieldDescriptor::new("spatial", "Spatial", FieldType::Bool));
        descriptor.fields.push(FieldDescriptor::new(
            "mode",
            "Mode",
            FieldType::Enum {
                variants: vec!["TwoD".to_string(), "ThreeD".to_string()],
            },
        ));
        let mut hidden = FieldDescriptor::new("internalGain", "Internal Gain", FieldType::F32);
        hidden.visibility.editor_visible = false;
        descriptor.fields.push(hidden);

        let mut manifest = DescriptorManifest::new();
        manifest.components.push(descriptor);
        manifest
    }

    fn audio_listener_node(id: &str) -> SceneNode {
        let mut node = SceneNode::new(id, "Audio Core");
        let mut listener = toml::Table::new();
        listener.insert("volume".to_string(), toml::Value::Float(1.0));
        node.components
            .insert("AudioListener".to_string(), toml::Value::Table(listener));
        node
    }

    /// A descriptor exercising every editor-kind branch: a bool, an enum, a
    /// scalar (F32), a vector (Vec3), and an inline-uneditable Array. The enum
    /// field's `display_name` deliberately differs from its `name` so tests can
    /// assert the routing key is the field NAME, not the label.
    fn typed_component_manifest() -> DescriptorManifest {
        let mut descriptor = ComponentDescriptor::new(
            DescriptorKey::new("acacia.test.TypedSample").unwrap(),
            "TypedSample",
            "Typed Sample",
            ComponentCategory::Custom("test".to_string()),
            ComponentClassification::authoring(),
        );
        descriptor
            .fields
            .push(FieldDescriptor::new("enabled", "Enabled", FieldType::Bool));
        descriptor.fields.push(FieldDescriptor::new(
            "mode",
            "Display Mode",
            FieldType::Enum {
                variants: vec!["Linear".to_string(), "Smooth".to_string()],
            },
        ));
        descriptor
            .fields
            .push(FieldDescriptor::new("gain", "Gain", FieldType::F32));
        descriptor
            .fields
            .push(FieldDescriptor::new("uv", "UV", FieldType::Vec2));
        descriptor
            .fields
            .push(FieldDescriptor::new("offset", "Offset", FieldType::Vec3));
        descriptor
            .fields
            .push(FieldDescriptor::new("bounds", "Bounds", FieldType::Vec4));
        descriptor.fields.push(FieldDescriptor::new(
            "orientation",
            "Orientation",
            FieldType::Quat,
        ));
        descriptor.fields.push(FieldDescriptor::new(
            "samples",
            "Samples",
            FieldType::Array {
                element: Box::new(FieldType::F32),
            },
        ));
        // An array of an editable composite element (Vec3) expands per-element.
        descriptor.fields.push(FieldDescriptor::new(
            "waypoints",
            "Waypoints",
            FieldType::Array {
                element: Box::new(FieldType::Vec3),
            },
        ));
        // A nested array element is not inline-editable, so this stays a single
        // read-only summary row (no expansion).
        descriptor.fields.push(FieldDescriptor::new(
            "indices",
            "Indices",
            FieldType::Array {
                element: Box::new(FieldType::Array {
                    element: Box::new(FieldType::U32),
                }),
            },
        ));
        descriptor
            .fields
            .push(FieldDescriptor::new("tint", "Tint", FieldType::Color));
        descriptor.fields.push(FieldDescriptor::new(
            "texture",
            "Texture",
            FieldType::AssetRef { asset_type: None },
        ));
        descriptor.fields.push(FieldDescriptor::new(
            "target",
            "Target",
            FieldType::EntityRef,
        ));
        let mut manifest = DescriptorManifest::new();
        manifest.components.push(descriptor);
        manifest
    }

    fn typed_component_node(id: &str) -> SceneNode {
        let mut node = SceneNode::new(id, "Typed");
        let mut table = toml::Table::new();
        table.insert("enabled".to_string(), toml::Value::Boolean(true));
        table.insert(
            "mode".to_string(),
            toml::Value::String("Smooth".to_string()),
        );
        table.insert("gain".to_string(), toml::Value::Float(0.5));
        table.insert(
            "uv".to_string(),
            toml::Value::Array(vec![toml::Value::Float(0.25), toml::Value::Float(0.75)]),
        );
        table.insert(
            "offset".to_string(),
            toml::Value::Array(vec![
                toml::Value::Float(1.0),
                toml::Value::Float(2.0),
                toml::Value::Float(3.0),
            ]),
        );
        table.insert(
            "bounds".to_string(),
            toml::Value::Array(vec![
                toml::Value::Float(1.0),
                toml::Value::Float(2.0),
                toml::Value::Float(3.0),
                toml::Value::Float(4.0),
            ]),
        );
        table.insert(
            "orientation".to_string(),
            toml::Value::Array(vec![
                toml::Value::Float(0.0),
                toml::Value::Float(0.0),
                toml::Value::Float(0.0),
                toml::Value::Float(1.0),
            ]),
        );
        table.insert(
            "tint".to_string(),
            toml::Value::Array(vec![
                toml::Value::Float(0.2),
                toml::Value::Float(0.4),
                toml::Value::Float(0.6),
                toml::Value::Float(1.0),
            ]),
        );
        table.insert(
            "texture".to_string(),
            toml::Value::String("11111111-1111-1111-1111-111111111111".to_string()),
        );
        table.insert(
            "target".to_string(),
            toml::Value::String("22222222-2222-2222-2222-222222222222".to_string()),
        );
        node.components
            .insert("TypedSample".to_string(), toml::Value::Table(table));
        node
    }

    fn typed_prefab_file(gain: f64) -> NodeFile {
        let mut comp = toml::Table::new();
        comp.insert("gain".to_string(), toml::Value::Float(gain));
        comp.insert("enabled".to_string(), toml::Value::Boolean(true));
        let mut components = toml::Table::new();
        components.insert("TypedSample".to_string(), toml::Value::Table(comp));
        NodeFile {
            header: NodeHeader {
                id: Uuid::from_u128(0x700),
                name: "typed_prefab".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::from_u128(0x701),
                name: "PrefabRoot".to_string(),
                order: 0,
                parent: None,
                dimension: None,
                transform_3d: Some(Transform3DData::default()),
                transform_2d: None,
                components,
                scripts: toml::Table::new(),
                instance: None,
                overrides: None,
            }],
        }
    }

    fn instance_scene_node(id: &str, prefab_path: &str, gain_override: Option<f64>) -> SceneNode {
        let mut node = SceneNode::new(id, "EnemyInstance");
        node.instance = Some(prefab_path.to_string());
        if let Some(gain) = gain_override {
            let mut field = toml::Table::new();
            field.insert("gain".to_string(), toml::Value::Float(gain));
            let mut comps = toml::Table::new();
            comps.insert("TypedSample".to_string(), toml::Value::Table(field));
            let mut overrides = toml::Table::new();
            overrides.insert("components".to_string(), toml::Value::Table(comps));
            node.overrides = Some(overrides);
        }
        node
    }

    struct CloneResolver(NodeFile);
    impl PrefabResolver for CloneResolver {
        fn resolve(&mut self, _source_path: &str) -> Result<NodeFile, NodeError> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn editor_prefab_expansion_matches_engine() {
        let prefab = typed_prefab_file(100.0);
        let path = "prefab://typed";
        let instance_id = Uuid::from_u128(0xF00).to_string();
        let instance = instance_scene_node(&instance_id, path, Some(50.0));

        // Editor expansion (in-memory prefab source, no filesystem).
        let mut state = EditorState::default();
        state
            .prefab_sources
            .insert(path.to_string(), prefab.clone());
        state.set_scene_nodes(vec![instance.clone()]);
        let editor_nodes = state.expanded_scene_nodes().to_vec();

        // Engine expansion over the same authored node.
        let file = NodeFile {
            header: NodeHeader {
                id: Uuid::from_u128(0xAAA),
                name: "scene".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![instance.to_node_data().unwrap()],
        };
        let (engine_file, _metas) =
            acacia_node::expand_all_instances(file, &mut CloneResolver(prefab)).unwrap();

        assert_eq!(editor_nodes.len(), engine_file.nodes.len());
        for engine_node in &engine_file.nodes {
            let editor_node = editor_nodes
                .iter()
                .find(|node| node.id == engine_node.id.to_string())
                .expect("editor produced the same expanded node id as the engine");
            assert_eq!(
                editor_node.components, engine_node.components,
                "component merge parity between editor and engine"
            );
        }
    }

    #[test]
    fn instance_override_marks_field_overridden_with_revert_value() {
        let prefab = typed_prefab_file(100.0); // baseline gain = 100
        let path = "prefab://typed";
        let instance_id = Uuid::from_u128(0xF00).to_string();
        let instance = instance_scene_node(&instance_id, path, Some(50.0)); // override gain = 50

        let mut state = EditorState::default();
        state.set_component_manifest(typed_component_manifest());
        state.prefab_sources.insert(path.to_string(), prefab);
        attach_scene_document(&mut state);
        state.set_scene_nodes(vec![instance]);
        state.select_node(&instance_id);

        let snapshot = state.snapshot();
        let gain_row = snapshot
            .inspector_fields
            .iter()
            .find(|field| field.field_key == "gain")
            .expect("gain row present");
        assert!(
            gain_row.is_overridden,
            "gain differs from the prefab baseline"
        );
        assert!(gain_row.revert_value.is_some());
        assert_ne!(
            gain_row.revert_value.as_deref(),
            Some(gain_row.value.as_str()),
            "revert value is the baseline, not the current value"
        );

        let enabled_row = snapshot
            .inspector_fields
            .iter()
            .find(|field| field.field_key == "enabled")
            .expect("enabled row present");
        assert!(
            !enabled_row.is_overridden,
            "enabled matches the prefab baseline"
        );
        assert!(enabled_row.revert_value.is_none());
    }

    #[test]
    fn instance_override_edit_revert_and_undo() {
        let path = "prefab://typed";
        let mut state = EditorState::default();
        state.set_component_manifest(typed_component_manifest());
        state
            .prefab_sources
            .insert(path.to_string(), typed_prefab_file(100.0));
        attach_scene_document(&mut state);

        let id = state.instantiate_node_asset(path, None).unwrap();
        // instantiate selects the new instance; it shows the prefab baseline.
        let baseline_snapshot = state.snapshot();
        let gain = baseline_snapshot
            .inspector_fields
            .iter()
            .find(|field| field.field_key == "gain")
            .expect("gain row");
        assert_eq!(gain.value, "100");
        assert!(!gain.is_overridden);

        // Editing the instance records a delta on the authored root.
        state
            .set_selected_node_component_field("TypedSample", "gain", "50")
            .unwrap();
        let authored = state.scene_nodes.iter().find(|n| n.id == id).unwrap();
        assert!(authored.overrides.is_some(), "override delta recorded");
        let overridden = state.snapshot();
        let gain = overridden
            .inspector_fields
            .iter()
            .find(|field| field.field_key == "gain")
            .unwrap();
        assert!(gain.is_overridden);
        assert_eq!(gain.value, "50");

        // Reverting removes the delta and prunes the now-empty overrides table.
        state
            .revert_instance_property(&id, "TypedSample", "gain")
            .unwrap();
        let authored = state.scene_nodes.iter().find(|n| n.id == id).unwrap();
        assert!(authored.overrides.is_none(), "delta pruned on revert");
        let reverted = state.snapshot();
        let gain = reverted
            .inspector_fields
            .iter()
            .find(|field| field.field_key == "gain")
            .unwrap();
        assert!(!gain.is_overridden);
        assert_eq!(gain.value, "100");

        // Undo restores the override.
        state.undo();
        let restored = state.snapshot();
        let gain = restored
            .inspector_fields
            .iter()
            .find(|field| field.field_key == "gain")
            .unwrap();
        assert!(gain.is_overridden);
        assert_eq!(gain.value, "50");
    }

    #[test]
    fn editing_instance_field_to_baseline_clears_the_override() {
        let path = "prefab://typed";
        let mut state = EditorState::default();
        state.set_component_manifest(typed_component_manifest());
        state
            .prefab_sources
            .insert(path.to_string(), typed_prefab_file(100.0));
        attach_scene_document(&mut state);
        let id = state.instantiate_node_asset(path, None).unwrap();

        state
            .set_selected_node_component_field("TypedSample", "gain", "50")
            .unwrap();
        assert!(state
            .scene_nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap()
            .overrides
            .is_some());

        // Setting it back to the prefab value auto-clears the delta.
        state
            .set_selected_node_component_field("TypedSample", "gain", "100")
            .unwrap();
        assert!(state
            .scene_nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap()
            .overrides
            .is_none());
    }

    #[test]
    fn revert_all_drops_every_override() {
        let path = "prefab://typed";
        let mut state = EditorState::default();
        state.set_component_manifest(typed_component_manifest());
        state
            .prefab_sources
            .insert(path.to_string(), typed_prefab_file(100.0));
        attach_scene_document(&mut state);
        let id = state.instantiate_node_asset(path, None).unwrap();

        state
            .set_selected_node_component_field("TypedSample", "gain", "50")
            .unwrap();
        state.revert_all_instance_overrides(&id).unwrap();
        assert!(state
            .scene_nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap()
            .overrides
            .is_none());
    }

    #[test]
    fn instantiate_under_explicit_parent_lands_the_subtree_and_undo_removes_it() {
        // Drag-drop onto a hierarchy node parents the new instance under that
        // node as ONE undoable command. Set up a host node in the scene, then
        // instantiate the prefab beneath it.
        let path = "prefab://typed";
        let parent_id = Uuid::from_u128(0xABC).to_string();
        let mut state = EditorState::default();
        state.set_component_manifest(typed_component_manifest());
        state
            .prefab_sources
            .insert(path.to_string(), typed_prefab_file(100.0));
        attach_scene_document(&mut state);
        state.set_scene_nodes(vec![SceneNode::new(&parent_id, "Host")]);

        let undo_label_before = state.snapshot().undo_label;
        let id = state
            .instantiate_node_asset(path, Some(parent_id.clone()))
            .expect("instantiate under an existing parent succeeds");

        // The new instance lives in the scene, parented under the drop target.
        let instance = state
            .scene_nodes
            .iter()
            .find(|node| node.id == id)
            .expect("new instance present in the scene");
        assert_eq!(
            instance.parent_id.as_deref(),
            Some(parent_id.as_str()),
            "instance is parented under the drop target node"
        );
        assert_eq!(
            instance.instance.as_deref(),
            Some(path),
            "instance references the node asset it was created from"
        );

        // It is a single undo step: one undo removes the instance entirely and
        // restores the lone host node.
        let after_undo_label = state.snapshot().undo_label;
        assert_ne!(
            after_undo_label, undo_label_before,
            "instantiate pushed exactly one history entry"
        );
        state.undo();
        assert!(
            !state.scene_nodes.iter().any(|node| node.id == id),
            "undo removes the instantiated subtree entirely"
        );
        assert!(
            state.scene_nodes.iter().any(|node| node.id == parent_id),
            "the host node survives the undo"
        );
    }

    #[test]
    fn instantiate_under_a_missing_parent_errors_cleanly_without_mutating() {
        // A drop onto a node that no longer exists (e.g. it was deleted mid-drag)
        // must error without touching the scene or the history.
        let path = "prefab://typed";
        let mut state = EditorState::default();
        state.set_component_manifest(typed_component_manifest());
        state
            .prefab_sources
            .insert(path.to_string(), typed_prefab_file(100.0));
        attach_scene_document(&mut state);
        state.set_scene_nodes(vec![SceneNode::new(
            &Uuid::from_u128(0x1).to_string(),
            "Host",
        )]);

        let before_count = state.scene_nodes.len();
        let before_undo_label = state.snapshot().undo_label;

        let result = state.instantiate_node_asset(path, Some("does-not-exist".to_string()));
        assert!(
            matches!(result, Err(EditorStateError::MissingParent { .. })),
            "a missing parent is reported as MissingParent, got {result:?}"
        );
        assert_eq!(
            state.scene_nodes.len(),
            before_count,
            "the failed instantiate left the scene untouched"
        );
        assert_eq!(
            state.snapshot().undo_label,
            before_undo_label,
            "the failed instantiate pushed no history entry"
        );
    }

    #[test]
    fn instantiate_without_a_scene_document_errors_cleanly() {
        // With no world open there is nowhere to place the instance; the command
        // must error rather than panic or silently no-op.
        let path = "prefab://typed";
        let mut state = EditorState::default();
        state.set_component_manifest(typed_component_manifest());
        state
            .prefab_sources
            .insert(path.to_string(), typed_prefab_file(100.0));

        let result = state.instantiate_node_asset(path, None);
        assert!(
            matches!(result, Err(EditorStateError::NoSceneDocument)),
            "no scene document is reported as NoSceneDocument, got {result:?}"
        );
    }

    #[test]
    fn inspector_sections_group_by_component_and_track_fold() {
        let mut state = EditorState::default();
        state.set_component_manifest(typed_component_manifest());
        attach_scene_document(&mut state);
        let node = typed_component_node(&Uuid::from_u128(0x1).to_string());
        let node_id = node.id.clone();
        state.set_scene_nodes(vec![node]);
        state.select_node(&node_id);

        let sections = state.snapshot().inspector_sections;
        // Node + Transform + the TypedSample component.
        assert!(sections.iter().any(|s| s.kind == SectionKind::Intrinsic));
        assert!(sections.iter().any(|s| s.kind == SectionKind::Transform));
        let component = sections
            .iter()
            .find(|s| s.kind == SectionKind::Component)
            .expect("component section");
        assert!(component.is_removable);
        assert!(!component.collapsed);
        let fold_key = component.fold_key.clone();

        // Folding is sticky and survives a re-snapshot.
        state.toggle_section_fold(&fold_key);
        let folded = state.snapshot().inspector_sections;
        assert!(
            folded
                .iter()
                .find(|s| s.fold_key == fold_key)
                .unwrap()
                .collapsed
        );

        // Transform / Node sections are never removable.
        assert!(folded
            .iter()
            .filter(|s| matches!(s.kind, SectionKind::Intrinsic | SectionKind::Transform))
            .all(|s| !s.is_removable));

        // Expand-all clears the fold state.
        state.set_all_sections_folded(false);
        assert!(state
            .snapshot()
            .inspector_sections
            .iter()
            .all(|s| !s.collapsed));
    }

    #[test]
    fn raw_component_sections_keep_component_identity() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let id = Uuid::from_u128(0x1).to_string();
        let mut node = SceneNode::new(id.clone(), "Sprite");
        let mut sprite = toml::Table::new();
        sprite.insert("Visible".to_string(), toml::Value::Boolean(true));
        sprite.insert("SortLayer".to_string(), toml::Value::Integer(1));
        node.components
            .insert("SpriteRenderer2D".to_string(), toml::Value::Table(sprite));
        state.set_scene_nodes(vec![node]);
        state.select_node(&id);

        let snapshot = state.snapshot();
        let component = snapshot
            .inspector_sections
            .iter()
            .find(|section| section.fold_key == "SpriteRenderer2D")
            .expect("raw component section");
        assert_eq!(component.kind, SectionKind::Component);
        assert_eq!(component.title, "SpriteRenderer2D");
        assert_eq!(component.component, "SpriteRenderer2D");
        assert!(component.is_removable);
        assert!(component
            .fields
            .iter()
            .all(|field| field.component == "SpriteRenderer2D"));
    }

    #[test]
    fn non_instance_nodes_never_report_overrides() {
        let mut state = EditorState::default();
        state.set_component_manifest(typed_component_manifest());
        attach_scene_document(&mut state);
        let node = typed_component_node(&Uuid::from_u128(0x1).to_string());
        let node_id = node.id.clone();
        state.set_scene_nodes(vec![node]);
        state.select_node(&node_id);

        let snapshot = state.snapshot();
        assert!(
            snapshot
                .inspector_fields
                .iter()
                .all(|field| !field.is_overridden && field.revert_value.is_none()),
            "a plain (non-instance) node has no overrides"
        );
    }

    #[test]
    fn default_state_is_empty_and_honest() {
        let snapshot = EditorState::default().snapshot();

        assert_eq!(snapshot.project_name, "No Project");
        assert!(snapshot.project_path.is_empty());
        assert!(snapshot.scene_nodes.is_empty());
        assert!(snapshot.assets.is_empty());
        assert!(snapshot.console_entries.is_empty());
        assert_eq!(snapshot.viewport_status, "No world loaded.");
        assert!(!snapshot.is_world_dirty);
        assert!(!snapshot.is_asset_registry_dirty);
        assert!(!snapshot.is_project_settings_dirty);
        assert!(!snapshot.are_scripts_dirty);
        assert!(!snapshot.is_project_dirty);
        assert_eq!(snapshot.dirty_state, EditorDirtyState::default());
        assert!(!snapshot.can_undo);
        assert!(!snapshot.can_redo);
    }

    #[test]
    fn scene_create_rename_delete_and_undo_round_trip() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);

        state.create_scene_node();
        state.rename_selected_node("Player").unwrap();
        let created_snapshot = state.snapshot();

        assert_eq!(created_snapshot.scene_nodes.len(), 1);
        assert_eq!(created_snapshot.selected_node_name, "Player");
        assert!(created_snapshot.can_save_world);
        assert!(created_snapshot.is_world_dirty);

        state.delete_selected_node();
        assert_eq!(state.snapshot().scene_nodes.len(), 1);

        state.create_scene_node();
        state.delete_selected_node();
        assert_eq!(state.snapshot().scene_nodes.len(), 1);

        state.undo();
        assert_eq!(state.snapshot().scene_nodes.len(), 2);

        state.undo();
        assert_eq!(state.snapshot().selected_node_name, "Player");
    }

    #[test]
    fn scene_dirty_state_tracks_save_and_undo_to_saved_nodes() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(root_id.clone(), "Root")]);

        assert!(!state.snapshot().is_world_dirty);

        state.select_node(&root_id);
        state.rename_selected_node("Player").unwrap();
        assert!(state.snapshot().is_world_dirty);

        state.mark_scene_saved();
        assert!(!state.snapshot().is_world_dirty);

        state.rename_selected_node("Camera").unwrap();
        assert!(state.snapshot().is_world_dirty);

        state.undo();
        assert!(!state.snapshot().is_world_dirty);
    }

    #[test]
    fn dirty_state_tracks_assets_settings_and_scripts_independently() {
        let mut state = EditorState::default();
        state.set_assets(vec![AssetEntry::new(
            "asset-1",
            "main.acacia",
            "Node File",
            "assets/scenes/main.acacia",
        )]);

        assert!(!state.snapshot().is_project_dirty);

        state.set_assets_dirty(vec![AssetEntry::new(
            "asset-2",
            "player.cs",
            "Script",
            "assets/scripts/player.cs",
        )]);
        let snapshot = state.snapshot();
        assert!(snapshot.is_asset_registry_dirty);
        assert!(snapshot.is_project_dirty);
        assert_eq!(
            snapshot.dirty_state,
            EditorDirtyState {
                scene: false,
                asset_registry: true,
                project_settings: false,
                scripts: false,
            }
        );

        state.mark_assets_saved();
        state.mark_project_settings_dirty();
        state.mark_scripts_dirty();
        let snapshot = state.snapshot();
        assert!(!snapshot.is_asset_registry_dirty);
        assert!(snapshot.is_project_settings_dirty);
        assert!(snapshot.are_scripts_dirty);
        assert!(snapshot.is_project_dirty);

        state.mark_project_settings_saved();
        state.mark_scripts_saved();
        assert!(!state.snapshot().is_project_dirty);
    }

    #[test]
    fn asset_registry_replacements_are_undoable() {
        let mut state = EditorState::default();
        state.set_assets(vec![AssetEntry::new(
            "asset-1",
            "main.acacia",
            "Node File",
            "assets/scenes/main.acacia",
        )]);
        state.select_asset("asset-1");

        state.replace_assets_undoable(
            "Import asset",
            vec![AssetEntry::new(
                "asset-2",
                "player.prefab",
                "Prefab",
                "assets/player.prefab",
            )],
        );
        let imported = state.snapshot();
        assert!(imported.is_asset_registry_dirty);
        assert!(imported.can_undo);
        assert_eq!(imported.undo_label, "Import asset");
        assert_eq!(imported.assets[0].id, "asset-2");
        assert!(imported.selected_asset_id.is_empty());

        state.undo();
        let restored = state.snapshot();
        assert!(!restored.is_asset_registry_dirty);
        assert_eq!(restored.assets[0].id, "asset-1");
        assert_eq!(restored.selected_asset_id, "asset-1");

        state.redo();
        let redone = state.snapshot();
        assert!(redone.is_asset_registry_dirty);
        assert_eq!(redone.assets[0].id, "asset-2");
        assert!(redone.selected_asset_id.is_empty());
    }

    #[test]
    fn selection_tool_and_asset_refresh_do_not_dirty_scene() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(root_id.clone(), "Root")]);
        state.set_assets(vec![AssetEntry::new(
            "asset-1",
            "main.acacia",
            "Node File",
            "assets/scenes/main.acacia",
        )]);

        state.select_node(&root_id);
        state.activate_tool("move");
        state.set_assets(vec![AssetEntry::new(
            "asset-2",
            "player.cs",
            "Script",
            "assets/scripts/player.cs",
        )]);

        assert!(!state.snapshot().is_world_dirty);
    }

    #[test]
    fn duplicate_selected_node_creates_sibling_and_can_redo() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root_id.clone(), "Root"),
            SceneNode::new(Uuid::new_v4().to_string(), "Camera").with_parent_id(Some(root_id)),
        ]);
        let original_id = state.snapshot().scene_nodes[0].id.clone();

        let camera_id = state.snapshot().scene_nodes[1].id.clone();
        state.select_node(&camera_id);
        state.duplicate_selected_node();
        let duplicate_snapshot = state.snapshot();

        assert_eq!(duplicate_snapshot.scene_nodes.len(), 3);
        assert_eq!(duplicate_snapshot.selected_node_name, "Camera Copy");

        state.undo();
        assert_eq!(state.snapshot().scene_nodes.len(), 2);

        state.redo();
        assert_eq!(state.snapshot().scene_nodes.len(), 3);
        assert_eq!(state.snapshot().selected_node_name, "Camera Copy");
        assert_ne!(original_id, state.snapshot().selected_node_id);
    }

    #[test]
    fn create_without_selection_adds_new_world_root() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(root_id.clone(), "Root")]);

        state.create_scene_node();
        let snapshot = state.snapshot();

        assert_eq!(snapshot.scene_nodes.len(), 2);
        assert_eq!(
            snapshot
                .scene_nodes
                .iter()
                .filter(|node| node.parent_id.is_none())
                .count(),
            2
        );
        assert!(snapshot
            .scene_nodes
            .iter()
            .any(|node| node.id == snapshot.selected_node_id && node.parent_id.is_none()));
    }

    #[test]
    fn duplicate_root_duplicates_subtree_without_second_root() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        let child_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root_id.clone(), "Root"),
            SceneNode::new(child_id, "Child").with_parent_id(Some(root_id.clone())),
        ]);

        state.select_node(&root_id);
        state.duplicate_selected_node();
        let snapshot = state.snapshot();

        assert_eq!(snapshot.scene_nodes.len(), 4);
        assert_eq!(
            snapshot
                .scene_nodes
                .iter()
                .filter(|node| node.parent_id.is_none())
                .count(),
            1
        );
        let copied_root = snapshot
            .scene_nodes
            .iter()
            .find(|node| node.name == "Root Copy")
            .unwrap();
        assert_eq!(copied_root.parent_id.as_deref(), Some(root_id.as_str()));
        assert!(snapshot.scene_nodes.iter().any(|node| {
            node.name == "Child" && node.parent_id.as_deref() == Some(copied_root.id.as_str())
        }));
    }

    #[test]
    fn reparent_moves_child_and_updates_order() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        let parent_a = Uuid::new_v4().to_string();
        let parent_b = Uuid::new_v4().to_string();
        let child_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root_id.clone(), "Root"),
            SceneNode::new(parent_a.clone(), "ParentA")
                .with_parent_id(Some(root_id.clone()))
                .with_order(0),
            SceneNode::new(parent_b.clone(), "ParentB")
                .with_parent_id(Some(root_id.clone()))
                .with_order(1),
            SceneNode::new(child_id.clone(), "Child")
                .with_parent_id(Some(parent_a.clone()))
                .with_order(0),
            SceneNode::new(Uuid::new_v4().to_string(), "Sibling")
                .with_parent_id(Some(parent_b.clone()))
                .with_order(7),
        ]);

        state.reparent_node(&child_id, Some(&parent_b)).unwrap();
        let snapshot = state.snapshot();
        let child = snapshot
            .scene_nodes
            .iter()
            .find(|node| node.id == child_id)
            .unwrap();

        assert_eq!(child.parent_id.as_deref(), Some(parent_b.as_str()));
        assert_eq!(child.order, 8);
        assert!(snapshot.can_undo);
        assert_eq!(snapshot.undo_label, "Reparent Child");
    }

    #[test]
    fn reparent_undo_restores_prior_parent_and_order_then_redo() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        let parent_a = Uuid::new_v4().to_string();
        let parent_b = Uuid::new_v4().to_string();
        let child_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root_id.clone(), "Root"),
            SceneNode::new(parent_a.clone(), "ParentA")
                .with_parent_id(Some(root_id.clone()))
                .with_order(0),
            SceneNode::new(parent_b.clone(), "ParentB")
                .with_parent_id(Some(root_id.clone()))
                .with_order(1),
            SceneNode::new(child_id.clone(), "Child")
                .with_parent_id(Some(parent_a.clone()))
                .with_order(3),
        ]);

        state.reparent_node(&child_id, Some(&parent_b)).unwrap();
        state.undo();
        let restored = state.snapshot();
        let child = restored
            .scene_nodes
            .iter()
            .find(|node| node.id == child_id)
            .unwrap();
        assert_eq!(child.parent_id.as_deref(), Some(parent_a.as_str()));
        assert_eq!(child.order, 3);

        state.redo();
        let redone = state.snapshot();
        let child = redone
            .scene_nodes
            .iter()
            .find(|node| node.id == child_id)
            .unwrap();
        assert_eq!(child.parent_id.as_deref(), Some(parent_b.as_str()));
        assert_eq!(child.order, 0);
    }

    #[test]
    fn reparent_under_self_is_rejected_without_mutation() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        let child_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root_id.clone(), "Root"),
            SceneNode::new(child_id.clone(), "Child")
                .with_parent_id(Some(root_id.clone()))
                .with_order(0),
        ]);
        let before = state.snapshot().scene_nodes;

        let result = state.reparent_node(&child_id, Some(&child_id));

        assert!(matches!(result, Err(EditorStateError::CyclicHierarchy(_))));
        assert_eq!(state.snapshot().scene_nodes, before);
        assert!(!state.snapshot().can_undo);
    }

    #[test]
    fn reparent_under_descendant_is_rejected_without_mutation() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        let parent_id = Uuid::new_v4().to_string();
        let child_id = Uuid::new_v4().to_string();
        let grandchild_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root_id.clone(), "Root"),
            SceneNode::new(parent_id.clone(), "Parent")
                .with_parent_id(Some(root_id.clone()))
                .with_order(0),
            SceneNode::new(child_id.clone(), "Child")
                .with_parent_id(Some(parent_id.clone()))
                .with_order(0),
            SceneNode::new(grandchild_id.clone(), "Grandchild")
                .with_parent_id(Some(child_id.clone()))
                .with_order(0),
        ]);
        let before = state.snapshot().scene_nodes;

        let result = state.reparent_node(&parent_id, Some(&grandchild_id));

        assert!(matches!(result, Err(EditorStateError::CyclicHierarchy(_))));
        assert_eq!(state.snapshot().scene_nodes, before);
        assert!(!state.snapshot().can_undo);
    }

    #[test]
    fn reparent_to_current_parent_is_noop() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        let child_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root_id.clone(), "Root"),
            SceneNode::new(child_id.clone(), "Child")
                .with_parent_id(Some(root_id.clone()))
                .with_order(5),
        ]);
        let before = state.snapshot().scene_nodes;

        let result = state.reparent_node(&child_id, Some(&root_id));

        assert!(result.is_ok());
        assert_eq!(state.snapshot().scene_nodes, before);
        assert!(!state.snapshot().can_undo);
    }

    #[test]
    fn reparent_to_root_allows_multiple_world_roots() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        let child_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root_id.clone(), "Root"),
            SceneNode::new(child_id.clone(), "Child")
                .with_parent_id(Some(root_id.clone()))
                .with_order(0),
        ]);
        let result = state.reparent_node(&child_id, None);

        assert!(result.is_ok());
        let snapshot = state.snapshot();
        assert!(snapshot
            .scene_nodes
            .iter()
            .any(|node| node.id == child_id && node.parent_id.is_none()));
        assert!(snapshot.can_undo);
    }

    #[test]
    fn reparent_unknown_child_is_rejected() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(root_id.clone(), "Root")]);

        let result = state.reparent_node("missing-id", Some(&root_id));

        assert!(matches!(
            result,
            Err(EditorStateError::InvalidNodeId(id)) if id == "missing-id"
        ));
        assert!(!state.snapshot().can_undo);
    }

    #[test]
    fn reparent_unknown_parent_is_rejected() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        let child_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root_id.clone(), "Root"),
            SceneNode::new(child_id.clone(), "Child")
                .with_parent_id(Some(root_id.clone()))
                .with_order(0),
        ]);

        let result = state.reparent_node(&child_id, Some("missing-parent"));

        assert!(matches!(
            result,
            Err(EditorStateError::InvalidParentNodeId(id)) if id == "missing-parent"
        ));
        assert!(!state.snapshot().can_undo);
    }

    #[test]
    fn delete_nodes_removes_multiple_subtrees_in_one_command() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root = Uuid::new_v4().to_string();
        let a = Uuid::new_v4().to_string();
        let a_child = Uuid::new_v4().to_string();
        let b = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root.clone(), "Root"),
            SceneNode::new(a.clone(), "A")
                .with_parent_id(Some(root.clone()))
                .with_order(0),
            SceneNode::new(a_child.clone(), "AChild")
                .with_parent_id(Some(a.clone()))
                .with_order(0),
            SceneNode::new(b.clone(), "B")
                .with_parent_id(Some(root.clone()))
                .with_order(1),
        ]);

        let result = state.delete_nodes(&[a.as_str(), b.as_str()]);
        assert!(result.is_ok());

        let snapshot = state.snapshot();
        let ids = snapshot
            .scene_nodes
            .iter()
            .map(|node| node.id.clone())
            .collect::<Vec<_>>();
        assert_eq!(ids, vec![root], "only the root should remain");
        // The whole batch collapses into a single undoable command.
        assert!(snapshot.can_undo);
        state.undo();
        assert_eq!(state.snapshot().scene_nodes.len(), 4);
    }

    #[test]
    fn delete_nodes_collapses_overlapping_descendant_selection() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root = Uuid::new_v4().to_string();
        let parent = Uuid::new_v4().to_string();
        let child = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root.clone(), "Root"),
            SceneNode::new(parent.clone(), "Parent")
                .with_parent_id(Some(root.clone()))
                .with_order(0),
            SceneNode::new(child.clone(), "Child")
                .with_parent_id(Some(parent.clone()))
                .with_order(0),
        ]);

        // Selecting both a node and one of its descendants deletes the subtree once.
        let result = state.delete_nodes(&[parent.as_str(), child.as_str()]);
        assert!(result.is_ok());
        let ids = state
            .snapshot()
            .scene_nodes
            .iter()
            .map(|node| node.id.clone())
            .collect::<Vec<_>>();
        assert_eq!(ids, vec![root]);
    }

    #[test]
    fn delete_nodes_refuses_to_remove_every_root() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root = Uuid::new_v4().to_string();
        let child = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root.clone(), "Root"),
            SceneNode::new(child.clone(), "Child")
                .with_parent_id(Some(root.clone()))
                .with_order(0),
        ]);
        let before = state.snapshot().scene_nodes;

        let result = state.delete_nodes(&[root.as_str()]);
        assert!(result.is_ok());
        assert_eq!(state.snapshot().scene_nodes, before);
        assert!(!state.snapshot().can_undo);
    }

    #[test]
    fn move_node_before_reorders_within_parent() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root = Uuid::new_v4().to_string();
        let a = Uuid::new_v4().to_string();
        let b = Uuid::new_v4().to_string();
        let c = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root.clone(), "Root"),
            SceneNode::new(a.clone(), "A")
                .with_parent_id(Some(root.clone()))
                .with_order(0),
            SceneNode::new(b.clone(), "B")
                .with_parent_id(Some(root.clone()))
                .with_order(1),
            SceneNode::new(c.clone(), "C")
                .with_parent_id(Some(root.clone()))
                .with_order(2),
        ]);

        // Move C before A -> the sibling order becomes C, A, B.
        let result = state.move_node(&c, &a, DropPosition::Before);
        assert!(result.is_ok());

        let snapshot = state.snapshot();
        let mut children = snapshot
            .scene_nodes
            .iter()
            .filter(|node| node.parent_id.as_deref() == Some(root.as_str()))
            .collect::<Vec<_>>();
        children.sort_by_key(|node| node.order);
        let order = children
            .iter()
            .map(|node| node.id.clone())
            .collect::<Vec<_>>();
        assert_eq!(order, vec![c, a, b]);
    }

    #[test]
    fn move_node_inside_reparents_as_last_child() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root = Uuid::new_v4().to_string();
        let a = Uuid::new_v4().to_string();
        let b = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root.clone(), "Root"),
            SceneNode::new(a.clone(), "A")
                .with_parent_id(Some(root.clone()))
                .with_order(0),
            SceneNode::new(b.clone(), "B")
                .with_parent_id(Some(root.clone()))
                .with_order(1),
        ]);

        let result = state.move_node(&b, &a, DropPosition::Inside);
        assert!(result.is_ok());

        let snapshot = state.snapshot();
        let b_node = snapshot
            .scene_nodes
            .iter()
            .find(|node| node.id == b)
            .unwrap();
        assert_eq!(b_node.parent_id.as_deref(), Some(a.as_str()));
    }

    #[test]
    fn move_node_into_own_descendant_is_rejected_as_cycle() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root = Uuid::new_v4().to_string();
        let parent = Uuid::new_v4().to_string();
        let child = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root.clone(), "Root"),
            SceneNode::new(parent.clone(), "Parent")
                .with_parent_id(Some(root.clone()))
                .with_order(0),
            SceneNode::new(child.clone(), "Child")
                .with_parent_id(Some(parent.clone()))
                .with_order(0),
        ]);
        let before = state.snapshot().scene_nodes;

        // Dropping a node inside its own descendant would create a cycle.
        let result = state.move_node(&parent, &child, DropPosition::Inside);
        assert!(matches!(result, Err(EditorStateError::CyclicHierarchy(_))));
        assert_eq!(state.snapshot().scene_nodes, before);
        assert!(!state.snapshot().can_undo);
    }

    #[test]
    fn move_node_after_reorders_within_parent() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root = Uuid::new_v4().to_string();
        let a = Uuid::new_v4().to_string();
        let b = Uuid::new_v4().to_string();
        let c = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root.clone(), "Root"),
            SceneNode::new(a.clone(), "A")
                .with_parent_id(Some(root.clone()))
                .with_order(0),
            SceneNode::new(b.clone(), "B")
                .with_parent_id(Some(root.clone()))
                .with_order(1),
            SceneNode::new(c.clone(), "C")
                .with_parent_id(Some(root.clone()))
                .with_order(2),
        ]);

        // Move A after C -> the sibling order becomes B, C, A.
        let result = state.move_node(&a, &c, DropPosition::After);
        assert!(result.is_ok());

        let snapshot = state.snapshot();
        let mut children = snapshot
            .scene_nodes
            .iter()
            .filter(|node| node.parent_id.as_deref() == Some(root.as_str()))
            .collect::<Vec<_>>();
        children.sort_by_key(|node| node.order);
        let order = children
            .iter()
            .map(|node| node.id.clone())
            .collect::<Vec<_>>();
        assert_eq!(order, vec![b, c, a]);
    }

    #[test]
    fn move_node_across_parents_before_reparents_and_repacks() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root = Uuid::new_v4().to_string();
        let p = Uuid::new_v4().to_string();
        let q = Uuid::new_v4().to_string();
        let x = Uuid::new_v4().to_string();
        let y = Uuid::new_v4().to_string();
        let z = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root.clone(), "Root"),
            SceneNode::new(p.clone(), "P")
                .with_parent_id(Some(root.clone()))
                .with_order(0),
            SceneNode::new(q.clone(), "Q")
                .with_parent_id(Some(root.clone()))
                .with_order(1),
            SceneNode::new(x.clone(), "X")
                .with_parent_id(Some(p.clone()))
                .with_order(0),
            SceneNode::new(y.clone(), "Y")
                .with_parent_id(Some(p.clone()))
                .with_order(1),
            SceneNode::new(z.clone(), "Z")
                .with_parent_id(Some(q.clone()))
                .with_order(0),
        ]);

        // Move Z (child of Q) before Y (child of P): Z reparents into P at Y's slot.
        let result = state.move_node(&z, &y, DropPosition::Before);
        assert!(result.is_ok());

        let snapshot = state.snapshot();
        let z_node = snapshot
            .scene_nodes
            .iter()
            .find(|node| node.id == z)
            .unwrap();
        assert_eq!(z_node.parent_id.as_deref(), Some(p.as_str()));
        let mut p_children = snapshot
            .scene_nodes
            .iter()
            .filter(|node| node.parent_id.as_deref() == Some(p.as_str()))
            .collect::<Vec<_>>();
        p_children.sort_by_key(|node| node.order);
        let order = p_children
            .iter()
            .map(|node| node.id.clone())
            .collect::<Vec<_>>();
        assert_eq!(order, vec![x, z, y]);
    }

    #[test]
    fn move_node_before_root_allows_multiple_world_roots() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root = Uuid::new_v4().to_string();
        let child = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![
            SceneNode::new(root.clone(), "Root"),
            SceneNode::new(child.clone(), "Child")
                .with_parent_id(Some(root.clone()))
                .with_order(0),
        ]);
        let result = state.move_node(&child, &root, DropPosition::Before);
        assert!(result.is_ok());
        let snapshot = state.snapshot();
        assert!(snapshot
            .scene_nodes
            .iter()
            .any(|node| node.id == child && node.parent_id.is_none()));
        assert!(snapshot.can_undo);
    }

    #[test]
    fn duplicate_long_name_stays_loader_valid() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        let long_name = "a".repeat(MAX_NODE_NAME_LEN);
        state.set_scene_nodes(vec![SceneNode::new(root_id.clone(), long_name)]);

        state.select_node(&root_id);
        state.duplicate_selected_node();
        let snapshot = state.snapshot();
        let duplicate = snapshot
            .scene_nodes
            .iter()
            .find(|node| node.id == snapshot.selected_node_id)
            .unwrap();

        assert!(duplicate.name.len() <= MAX_NODE_NAME_LEN);
        assert!(validate_scene_node_name(&duplicate.id, &duplicate.name).is_ok());
    }

    #[test]
    fn delete_only_root_is_blocked() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(root_id.clone(), "Root")]);

        state.select_node(&root_id);
        state.delete_selected_node();
        let snapshot = state.snapshot();

        assert_eq!(snapshot.scene_nodes.len(), 1);
        assert_eq!(snapshot.scene_nodes[0].id, root_id);
        assert!(snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message == "Root node cannot be deleted."));
    }

    #[test]
    fn to_node_file_allows_multiple_world_roots() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_scene_nodes(vec![
            SceneNode::new(Uuid::new_v4().to_string(), "Root"),
            SceneNode::new(Uuid::new_v4().to_string(), "Second Root"),
        ]);

        let result = state.to_node_file();

        assert_eq!(result.unwrap().nodes.len(), 2);
    }

    #[test]
    fn to_node_file_rejects_loader_invalid_node_name() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_scene_nodes(vec![SceneNode::new(Uuid::new_v4().to_string(), "bad/name")]);

        let result = state.to_node_file();

        assert!(matches!(
            result,
            Err(EditorStateError::InvalidNodeName { .. })
        ));
    }

    #[test]
    fn to_node_file_rejects_nonfinite_transform() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_scene_nodes(vec![SceneNode::new(Uuid::new_v4().to_string(), "Root")
            .with_transform([f32::NAN, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0])]);

        let result = state.to_node_file();

        assert!(matches!(
            result,
            Err(EditorStateError::InvalidTransform { .. })
        ));
    }

    #[test]
    fn to_node_file_rejects_zero_rotation() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_scene_nodes(vec![SceneNode::new(Uuid::new_v4().to_string(), "Root")
            .with_transform([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0], [1.0, 1.0, 1.0])]);

        let result = state.to_node_file();

        assert!(matches!(
            result,
            Err(EditorStateError::InvalidTransform { .. })
        ));
    }

    #[test]
    fn to_node_file_accepts_loader_valid_small_rotation() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_scene_nodes(vec![SceneNode::new(Uuid::new_v4().to_string(), "Root")
            .with_transform([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0001], [1.0, 1.0, 1.0])]);

        let result = state.to_node_file();

        assert!(result.is_ok());
    }

    #[test]
    fn rename_allows_empty_loader_valid_name() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let root_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(root_id.clone(), "Root")]);
        state.select_node(&root_id);

        let result = state.rename_selected_node("");
        let snapshot = state.snapshot();

        assert!(result.is_ok());
        assert_eq!(snapshot.selected_node_name, "");
        assert!(state.to_node_file().is_ok());
    }

    #[test]
    fn to_node_file_preserves_scene_node_fields() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let node_id = Uuid::new_v4();
        state.set_scene_nodes(vec![SceneNode::new(node_id.to_string(), "Player")
            .with_transform([1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0], [2.0, 2.0, 2.0])]);

        let node_file = state.to_node_file().unwrap();

        assert_eq!(node_file.nodes[0].id, node_id);
        assert_eq!(node_file.nodes[0].name, "Player");
        let transform_3d = node_file.nodes[0].transform_3d.as_ref().unwrap();
        assert_eq!(transform_3d.position, [1.0, 2.0, 3.0]);
        assert_eq!(transform_3d.scale, [2.0, 2.0, 2.0]);
    }

    #[test]
    fn transform_edit_updates_selected_node_and_supports_undo() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(node_id.clone(), "Player")]);
        state.select_node(&node_id);

        state
            .set_selected_node_transform_field("position", "1, 2, 3")
            .unwrap();
        let edited_snapshot = state.snapshot();

        assert_eq!(edited_snapshot.selected_node_position, "1, 2, 3");
        assert_eq!(
            edited_snapshot.inspector_fields[3].value,
            "1.000, 2.000, 3.000"
        );

        state.undo();

        assert_eq!(state.snapshot().selected_node_position, "0, 0, 0");
    }

    #[test]
    fn transform_edit_rejects_invalid_input_without_mutating() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(node_id.clone(), "Player")]);
        state.select_node(&node_id);

        let result = state.set_selected_node_transform_field("scale", "1, nope, 3");

        assert!(matches!(
            result,
            Err(EditorStateError::InvalidTransformInput { .. })
        ));
        assert_eq!(state.snapshot().selected_node_scale, "1, 1, 1");
    }

    #[test]
    fn atomic_inspector_flush_preserves_all_pending_fields() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(node_id.clone(), "Player")]);
        state.select_node(&node_id);

        state
            .flush_selected_node_inspector(
                "Actor",
                "0.0001, 0.0002, 0.0003",
                "0, 0, 0, 0.0001",
                "2, 2, 2",
            )
            .unwrap();
        let node_file = state.to_node_file().unwrap();

        assert_eq!(state.snapshot().selected_node_name, "Actor");
        assert_eq!(
            state.snapshot().selected_node_position,
            "0.0001, 0.0002, 0.0003"
        );
        assert_eq!(state.snapshot().selected_node_rotation, "0, 0, 0, 0.0001");
        let transform_3d = node_file.nodes[0].transform_3d.as_ref().unwrap();
        assert_eq!(transform_3d.position, [0.0001, 0.0002, 0.0003]);
        assert_eq!(transform_3d.rotation, [0.0, 0.0, 0.0, 0.0001]);
    }

    #[test]
    fn attach_script_to_selected_node_is_undoable_and_persistent() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(node_id.clone(), "Player")]);
        state.set_script_behavior_manifest(
            vec![script_behavior("SampleProject.Scripts.PlayerController")],
            None,
        );
        state.select_node(&node_id);

        state
            .attach_script_to_selected_node("PlayerController")
            .unwrap();
        let node_file = state.to_node_file().unwrap();

        assert!(node_file.nodes[0].scripts.contains_key("PlayerController"));
        // An attached script with no serialized fields still renders one
        // read-only row grouped under the script name.
        assert!(state.snapshot().inspector_fields.iter().any(|field| {
            field.group == "PlayerController"
                && field.name == "Script"
                && field.value == "PlayerController"
                && field.is_script
                && !field.editable
        }));

        state.undo();

        assert!(!state.to_node_file().unwrap().nodes[0]
            .scripts
            .contains_key("PlayerController"));
    }

    /// Build a node whose `PlayerController` script carries one serialized field
    /// of every base type the inspector understands, so the typed-row tests can
    /// assert each widget mapping from a single fixture.
    fn scripted_node(id: &str) -> SceneNode {
        let mut fields = toml::Table::new();
        fields.insert("enabled".to_string(), toml::Value::Boolean(true));
        fields.insert("lives".to_string(), toml::Value::Integer(3));
        fields.insert("speed".to_string(), toml::Value::Float(2.5));
        fields.insert("title".to_string(), toml::Value::String("Hero".to_string()));
        fields.insert(
            "scores".to_string(),
            toml::Value::Array(vec![toml::Value::Integer(1), toml::Value::Integer(2)]),
        );
        fields.insert(
            "weights".to_string(),
            toml::Value::Array(vec![toml::Value::Float(0.5), toml::Value::Float(1.5)]),
        );
        fields.insert(
            "tags".to_string(),
            toml::Value::Array(vec![
                toml::Value::String("a".to_string()),
                toml::Value::String("b".to_string()),
            ]),
        );
        fields.insert("empty".to_string(), toml::Value::Array(Vec::new()));
        fields.insert(
            "mixed".to_string(),
            toml::Value::Array(vec![
                toml::Value::Integer(1),
                toml::Value::String("two".to_string()),
            ]),
        );
        let mut nested = toml::Table::new();
        nested.insert("x".to_string(), toml::Value::Integer(1));
        nested.insert("y".to_string(), toml::Value::Integer(2));
        fields.insert("origin".to_string(), toml::Value::Table(nested));

        let mut node = SceneNode::new(id, "Player");
        node.scripts
            .insert("PlayerController".to_string(), toml::Value::Table(fields));
        node.refresh_inspector_fields();
        node
    }

    fn scripted_state() -> (EditorState, String) {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![scripted_node(&node_id)]);
        state.select_node(&node_id);
        // Reset the nodes a second time so selection history is cleared and the
        // no-op / edit-count assertions below start from a clean slate.
        state.set_scene_nodes(vec![scripted_node(&node_id)]);
        state.select_node(&node_id);
        (state, node_id)
    }

    fn script_row<'a>(snapshot: &'a EditorPanelSnapshot, name: &str) -> &'a InspectorField {
        snapshot
            .inspector_fields
            .iter()
            .find(|field| field.group == "PlayerController" && field.name == name)
            .unwrap_or_else(|| panic!("missing script row '{name}'"))
    }

    #[test]
    fn inspector_lock_keeps_target_when_selection_changes() {
        let a = Uuid::new_v4().to_string();
        let b = Uuid::new_v4().to_string();
        let mut state = EditorState::default();
        state.set_scene_nodes(vec![
            SceneNode::new(a.clone(), "A"),
            SceneNode::new(b.clone(), "B"),
        ]);

        state.select_node(&a);
        state.set_inspector_locked(true);
        state.select_node(&b);

        let snapshot = state.snapshot();
        assert_eq!(snapshot.selected_node_id, b);
        assert_eq!(snapshot.selected_node_name, "B");
        assert_eq!(snapshot.inspector_target_id, a);
        assert_eq!(snapshot.inspector_target_type, "node");
        assert_eq!(snapshot.inspector_selection_count, 1);
        assert!(snapshot.inspector_locked);
        assert!(snapshot.inspector_fields.iter().any(|field| {
            field.group == "Node"
                && field.name == "Id"
                && field.value == snapshot.inspector_target_id
        }));
    }

    #[test]
    fn locked_inspector_script_edit_targets_locked_node_without_selecting_it() {
        let a = Uuid::new_v4().to_string();
        let b = Uuid::new_v4().to_string();
        let mut state = EditorState::default();
        state.set_scene_nodes(vec![scripted_node(&a), SceneNode::new(b.clone(), "B")]);

        state.select_node(&a);
        state.set_inspector_locked(true);
        state.select_node(&b);
        state
            .set_node_script_field(&a, "PlayerController", "lives", "7")
            .unwrap();

        let snapshot = state.snapshot();
        assert_eq!(snapshot.selected_node_id, b);
        assert_eq!(snapshot.inspector_target_id, a);
        let scripted = snapshot
            .scene_nodes
            .iter()
            .find(|node| node.id == snapshot.inspector_target_id)
            .unwrap();
        assert_eq!(
            scripted
                .scripts
                .get("PlayerController")
                .and_then(toml::Value::as_table)
                .and_then(|table| table.get("lives"))
                .and_then(toml::Value::as_integer),
            Some(7)
        );
    }

    #[test]
    fn editor_kind_for_script_value_maps_each_base_type() {
        assert_eq!(
            editor_kind_for_script_value(&toml::Value::Boolean(true)),
            ("bool", true)
        );
        assert_eq!(
            editor_kind_for_script_value(&toml::Value::Integer(1)),
            ("text", true)
        );
        assert_eq!(
            editor_kind_for_script_value(&toml::Value::Float(1.0)),
            ("text", true)
        );
        assert_eq!(
            editor_kind_for_script_value(&toml::Value::String("x".to_string())),
            ("text", true)
        );
        assert_eq!(
            editor_kind_for_script_value(&toml::Value::Array(vec![
                toml::Value::Integer(1),
                toml::Value::Integer(2),
            ])),
            ("vec2", true)
        );
        assert_eq!(
            editor_kind_for_script_value(&toml::Value::Array(vec![
                toml::Value::Float(1.0),
                toml::Value::Float(2.0),
            ])),
            ("vec2", true)
        );
        assert_eq!(
            editor_kind_for_script_value(&toml::Value::Array(vec![
                toml::Value::Float(1.0),
                toml::Value::Float(2.0),
                toml::Value::Float(3.0),
            ])),
            ("vec3", true)
        );
        assert_eq!(
            editor_kind_for_script_value(&toml::Value::Array(vec![
                toml::Value::Float(1.0),
                toml::Value::Float(2.0),
                toml::Value::Float(3.0),
                toml::Value::Float(4.0),
            ])),
            ("vec4", true)
        );
        assert_eq!(
            editor_kind_for_script_value(&toml::Value::Array(Vec::new())),
            ("none", false)
        );
        assert_eq!(
            editor_kind_for_script_value(&toml::Value::Array(vec![toml::Value::String(
                "a".to_string()
            ),])),
            ("none", false)
        );
        assert_eq!(
            editor_kind_for_script_value(&toml::Value::Array(vec![
                toml::Value::Integer(1),
                toml::Value::String("two".to_string()),
            ])),
            ("none", false)
        );
        assert_eq!(
            editor_kind_for_script_value(&toml::Value::Table(toml::Table::new())),
            ("none", false)
        );
    }

    #[test]
    fn script_inspector_rows_are_typed_and_editable_per_field() {
        let (state, _) = scripted_state();
        let snapshot = state.snapshot();

        let script = script_row(&snapshot, "Script");
        assert_eq!(script.editor_kind, "none");
        assert_eq!(script.value, "PlayerController");
        assert!(!script.editable);
        assert!(script.is_script);
        assert_eq!(script.component, "PlayerController");
        assert!(script.field_key.is_empty());

        let enabled = script_row(&snapshot, "enabled");
        assert_eq!(enabled.editor_kind, "bool");
        assert_eq!(enabled.value, "true");
        assert!(enabled.editable);
        assert!(enabled.is_script);
        assert_eq!(enabled.component, "PlayerController");
        assert_eq!(enabled.field_key, "enabled");

        let lives = script_row(&snapshot, "lives");
        assert_eq!(lives.editor_kind, "text");
        assert_eq!(lives.value, "3");
        assert!(lives.editable);

        let speed = script_row(&snapshot, "speed");
        assert_eq!(speed.editor_kind, "text");
        assert_eq!(speed.value, "2.5");
        assert!(speed.editable);

        let title = script_row(&snapshot, "title");
        assert_eq!(title.editor_kind, "text");
        assert_eq!(title.value, "Hero");
        assert!(title.editable);

        let scores = script_row(&snapshot, "scores");
        assert_eq!(scores.editor_kind, "vec2");
        assert_eq!(scores.value, "1, 2");
        assert!(scores.editable);

        let weights = script_row(&snapshot, "weights");
        assert_eq!(weights.editor_kind, "vec2");
        assert_eq!(weights.value, "0.5, 1.5");
        assert!(weights.editable);

        let tags = script_row(&snapshot, "tags");
        assert_eq!(tags.editor_kind, "none");
        assert_eq!(tags.value, "a, b");
        assert!(!tags.editable);

        let empty = script_row(&snapshot, "empty");
        assert_eq!(empty.editor_kind, "none");
        assert_eq!(empty.value, "");
        assert!(!empty.editable);

        let mixed = script_row(&snapshot, "mixed");
        assert_eq!(mixed.editor_kind, "none");
        assert_eq!(mixed.value, "1, two");
        assert!(!mixed.editable);

        let origin = script_row(&snapshot, "origin");
        assert_eq!(origin.editor_kind, "none");
        assert_eq!(origin.value, "{2 fields}");
        assert!(!origin.editable);

        // Every script row carries the script flag, including the read-only
        // identity row Unity-style script components show above serialized
        // fields.
        assert!(snapshot
            .inspector_fields
            .iter()
            .filter(|field| field.group == "PlayerController")
            .all(|field| field.is_script));
    }

    #[test]
    fn script_scalar_edits_round_trip_and_preserve_type() {
        let (mut state, _) = scripted_state();

        state
            .set_selected_node_script_field("PlayerController", "enabled", "false")
            .unwrap();
        state
            .set_selected_node_script_field("PlayerController", "lives", "5")
            .unwrap();
        state
            .set_selected_node_script_field("PlayerController", "speed", "9.25")
            .unwrap();
        state
            .set_selected_node_script_field("PlayerController", "title", "Champion")
            .unwrap();

        let table = state.to_node_file().unwrap().nodes[0]
            .scripts
            .get("PlayerController")
            .and_then(toml::Value::as_table)
            .cloned()
            .unwrap();
        assert_eq!(table.get("enabled"), Some(&toml::Value::Boolean(false)));
        assert_eq!(table.get("lives"), Some(&toml::Value::Integer(5)));
        assert_eq!(table.get("speed"), Some(&toml::Value::Float(9.25)));
        assert_eq!(
            table.get("title"),
            Some(&toml::Value::String("Champion".to_string()))
        );

        assert!(state.snapshot().can_undo);
        state.undo();
        assert_eq!(
            state.to_node_file().unwrap().nodes[0]
                .scripts
                .get("PlayerController")
                .and_then(toml::Value::as_table)
                .and_then(|table| table.get("title")),
            Some(&toml::Value::String("Hero".to_string()))
        );
    }

    #[test]
    fn script_numeric_array_edits_preserve_element_type() {
        let (mut state, _) = scripted_state();

        state
            .set_selected_node_script_field("PlayerController", "scores", "7, 8, 9")
            .unwrap();
        state
            .set_selected_node_script_field("PlayerController", "weights", "0.25 0.75")
            .unwrap();

        let table = state.to_node_file().unwrap().nodes[0]
            .scripts
            .get("PlayerController")
            .and_then(toml::Value::as_table)
            .cloned()
            .unwrap();
        assert_eq!(
            table.get("scores"),
            Some(&toml::Value::Array(vec![
                toml::Value::Integer(7),
                toml::Value::Integer(8),
                toml::Value::Integer(9),
            ]))
        );
        assert_eq!(
            table.get("weights"),
            Some(&toml::Value::Array(vec![
                toml::Value::Float(0.25),
                toml::Value::Float(0.75),
            ]))
        );
    }

    #[test]
    fn script_field_edit_to_current_value_is_noop() {
        let (mut state, _) = scripted_state();

        let result = state.set_selected_node_script_field("PlayerController", "lives", "3");

        assert!(result.is_ok());
        assert!(!state.snapshot().can_undo);
    }

    #[test]
    fn script_field_edit_rejects_invalid_input_without_mutating() {
        let (mut state, _) = scripted_state();

        let bad_bool = state.set_selected_node_script_field("PlayerController", "enabled", "yes");
        assert!(matches!(
            bad_bool,
            Err(EditorStateError::InvalidScriptFieldValue { .. })
        ));
        let bad_int = state.set_selected_node_script_field("PlayerController", "lives", "abc");
        assert!(matches!(
            bad_int,
            Err(EditorStateError::InvalidScriptFieldValue { .. })
        ));
        let bad_array = state.set_selected_node_script_field("PlayerController", "scores", "1, x");
        assert!(matches!(
            bad_array,
            Err(EditorStateError::InvalidScriptFieldValue { .. })
        ));
        // Read-only kinds cannot be edited even with otherwise valid-looking text.
        let read_only = state.set_selected_node_script_field("PlayerController", "tags", "c, d");
        assert!(matches!(
            read_only,
            Err(EditorStateError::InvalidScriptFieldValue { .. })
        ));
        // An empty array is read-only too: the parser must agree with the
        // renderer and not treat the vacuous "all integers" case as editable.
        let empty_array = state.set_selected_node_script_field("PlayerController", "empty", "1, 2");
        assert!(matches!(
            empty_array,
            Err(EditorStateError::InvalidScriptFieldValue { .. })
        ));

        assert!(!state.snapshot().can_undo);
        let lives = script_row(&state.snapshot(), "lives").value.clone();
        assert_eq!(lives, "3");
    }

    #[test]
    fn script_field_edit_rejects_unknown_script_and_field() {
        let (mut state, _) = scripted_state();

        let unknown_script = state.set_selected_node_script_field("Missing", "lives", "1");
        assert!(matches!(
            unknown_script,
            Err(EditorStateError::UnknownScript { script }) if script == "Missing"
        ));

        let unknown_field =
            state.set_selected_node_script_field("PlayerController", "missing", "1");
        assert!(matches!(
            unknown_field,
            Err(EditorStateError::UnknownScriptField { script, field })
                if script == "PlayerController" && field == "missing"
        ));
    }

    #[test]
    fn script_field_edit_without_selection_warns() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);

        let result = state.set_selected_node_script_field("PlayerController", "lives", "1");

        assert!(matches!(result, Err(EditorStateError::NoSelectedNode)));
        assert!(state.snapshot().console_entries.iter().any(|entry| entry
            .message
            .contains("Select a node before editing scripts.")));
    }

    #[test]
    fn attach_script_accepts_registered_fully_qualified_name() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(node_id.clone(), "Player")]);
        state.set_script_behavior_manifest(
            vec![script_behavior("SampleProject.Scripts.PlayerController")],
            None,
        );
        state.select_node(&node_id);

        state
            .attach_script_to_selected_node("PlayerController")
            .unwrap();
        state
            .attach_script_to_selected_node("SampleProject.Scripts.PlayerController")
            .unwrap();
        let node_file = state.to_node_file().unwrap();

        assert_eq!(node_file.nodes[0].scripts.len(), 1);
        assert!(node_file.nodes[0].scripts.contains_key("PlayerController"));
    }

    #[test]
    fn attach_script_rejects_invalid_names() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(node_id.clone(), "Player")]);
        state.set_assets(vec![AssetEntry::new(
            "script-1",
            "PlayerController.cs",
            "Script",
            "assets/scripts/PlayerController.cs",
        )]);
        state.select_node(&node_id);

        let result = state.attach_script_to_selected_node("bad/name");

        assert!(matches!(
            result,
            Err(EditorStateError::InvalidScriptName(_))
        ));
    }

    #[test]
    fn attach_script_rejects_missing_compiled_behavior() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(node_id.clone(), "Player")]);
        state.select_node(&node_id);

        let result = state.attach_script_to_selected_node("PlayerController");

        assert!(matches!(
            result,
            Err(EditorStateError::MissingScriptBehavior(name)) if name == "PlayerController"
        ));
    }

    #[test]
    fn attach_script_rejects_unavailable_behavior_discovery() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(node_id.clone(), "Player")]);
        state.set_script_behavior_manifest(
            Vec::new(),
            Some("compiled script manifest was not found".to_string()),
        );
        state.select_node(&node_id);

        let result = state.attach_script_to_selected_node("PlayerController");

        assert!(matches!(
            result,
            Err(EditorStateError::ScriptBehaviorDiscoveryUnavailable(reason))
                if reason.contains("compiled script manifest")
        ));
    }

    #[test]
    fn attach_script_rejects_ambiguous_behavior_short_name() {
        let (mut state, node_id) =
            scene_with_script_behaviors(&["Game.PlayerController", "Tools.PlayerController"]);

        let result = state.attach_script_to_node(&node_id, "PlayerController");

        assert!(matches!(
            result,
            Err(EditorStateError::AmbiguousScriptBehavior { short_name, matches })
                if short_name == "PlayerController"
                    && matches.contains("Game.PlayerController")
                    && matches.contains("Tools.PlayerController")
        ));
    }

    fn script_behavior(full_name: &str) -> ScriptBehaviorEntry {
        ScriptBehaviorEntry {
            full_name: full_name.to_string(),
            simple_name: full_name
                .rsplit('.')
                .next()
                .unwrap_or(full_name)
                .to_string(),
            type_id: 1,
            callback_mask: 0,
        }
    }

    fn scene_with_script_behaviors(full_names: &[&str]) -> (EditorState, String) {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(node_id.clone(), "Player")]);
        let behaviors = full_names
            .iter()
            .map(|full_name| script_behavior(full_name))
            .collect();
        state.set_script_behavior_manifest(behaviors, None);
        (state, node_id)
    }

    #[test]
    fn attach_script_to_node_writes_and_detach_removes() {
        let (mut state, node_id) = scene_with_script_behaviors(&["Game.SampleBehaviour"]);

        state
            .attach_script_to_node(&node_id, "SampleBehaviour")
            .unwrap();
        let node_file = state.to_node_file().unwrap();
        assert!(node_file.nodes[0].scripts.contains_key("SampleBehaviour"));

        state
            .detach_script_from_node(&node_id, "SampleBehaviour")
            .unwrap();
        let node_file = state.to_node_file().unwrap();
        assert!(!node_file.nodes[0].scripts.contains_key("SampleBehaviour"));
    }

    /// Regression: attaching a native component must seed its real defaults. A
    /// bool field carrying `default_value = true` (harvested from the
    /// registry's `default_fn`) writes `Boolean(true)` into the node's
    /// component table; a bool field WITHOUT a `default_value` still falls back
    /// to `field_type_default_toml` (`Boolean(false)`).
    #[test]
    fn attach_component_seeds_bool_defaults_from_descriptor() {
        let mut descriptor = ComponentDescriptor::new(
            DescriptorKey::new("acacia.test.DefaultedSample").unwrap(),
            "DefaultedSample",
            "Defaulted Sample",
            ComponentCategory::Custom("test".to_string()),
            ComponentClassification::authoring(),
        );
        let mut enabled = FieldDescriptor::new("Enabled", "Enabled", FieldType::Bool);
        enabled.default_value = Some(DescriptorValue::new(true));
        descriptor.fields.push(enabled);
        // No default_value: must fall back to field_type_default_toml -> false.
        descriptor
            .fields
            .push(FieldDescriptor::new("Hidden", "Hidden", FieldType::Bool));
        let mut manifest = DescriptorManifest::new();
        manifest.components.push(descriptor);

        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_component_manifest(manifest);
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(node_id.clone(), "Player")]);

        state
            .attach_component_to_node(&node_id, "DefaultedSample")
            .unwrap();

        let node_file = state.to_node_file().unwrap();
        let table = node_file.nodes[0]
            .components
            .get("DefaultedSample")
            .and_then(toml::Value::as_table)
            .expect("component table");
        assert_eq!(table.get("Enabled"), Some(&toml::Value::Boolean(true)));
        assert_eq!(table.get("Hidden"), Some(&toml::Value::Boolean(false)));
    }

    /// Manifest mirroring the shape the preset path depends on: a `Camera3D`
    /// component, plus a `MeshFilter3D` + `MeshRenderer3D` pair where the renderer
    /// carries an `Enabled` bool defaulting to `true` (harvested from `default_fn`)
    /// so we can assert the descriptor default flows into the preset node.
    fn preset_test_manifest() -> DescriptorManifest {
        fn descriptor(key: &str, name: &str) -> ComponentDescriptor {
            ComponentDescriptor::new(
                DescriptorKey::new(key).unwrap(),
                name,
                name,
                ComponentCategory::Custom("test".to_string()),
                ComponentClassification::authoring(),
            )
        }

        let camera = descriptor("acacia.test.Camera3D", "Camera3D");
        let camera_2d = descriptor("acacia.test.Camera2D", "Camera2D");
        let filter = descriptor("acacia.test.MeshFilter3D", "MeshFilter3D");
        let mut renderer = descriptor("acacia.test.MeshRenderer3D", "MeshRenderer3D");
        let mut enabled = FieldDescriptor::new("Enabled", "Enabled", FieldType::Bool);
        enabled.default_value = Some(DescriptorValue::new(true));
        renderer.fields.push(enabled);

        let mut manifest = DescriptorManifest::new();
        manifest.components.push(camera);
        manifest.components.push(camera_2d);
        manifest.components.push(filter);
        manifest.components.push(renderer);
        manifest
    }

    #[test]
    fn create_preset_node_seeds_all_components_with_descriptor_defaults() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_component_manifest(preset_test_manifest());

        let node_id = state
            .create_scene_node_with_preset(
                "Mesh",
                &["MeshFilter3D", "MeshRenderer3D"],
                NodeDimension::D3,
            )
            .unwrap();

        let node_file = state.to_node_file().unwrap();
        assert_eq!(node_file.nodes.len(), 1);
        let node = &node_file.nodes[0];
        assert_eq!(node.name, "Mesh");
        assert!(node.components.contains_key("MeshFilter3D"));
        let renderer = node
            .components
            .get("MeshRenderer3D")
            .and_then(toml::Value::as_table)
            .expect("renderer component table");
        // The default_fn-harvested `Enabled = true` flows into the preset node.
        assert_eq!(renderer.get("Enabled"), Some(&toml::Value::Boolean(true)));
        // The new node is selected, exactly like bare creation.
        assert_eq!(state.snapshot().selected_node_id, node_id);
    }

    #[test]
    fn create_preset_node_is_a_single_undoable_command() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_component_manifest(preset_test_manifest());

        state
            .create_scene_node_with_preset("Camera", &["Camera3D"], NodeDimension::D3)
            .unwrap();
        assert_eq!(state.snapshot().scene_nodes.len(), 1);
        assert!(state.snapshot().can_undo);

        // A single undo removes the whole node (create + component attach is ONE
        // step, not two).
        state.undo();
        assert_eq!(state.snapshot().scene_nodes.len(), 0);
    }

    #[test]
    fn create_preset_node_uniquifies_the_base_name() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_component_manifest(preset_test_manifest());

        state
            .create_scene_node_with_preset("Camera", &["Camera3D"], NodeDimension::D3)
            .unwrap();
        // Clear the selection so the second node lands as a sibling root, not a
        // child, keeping the name comparison about uniquification only.
        state.clear_selection();
        state
            .create_scene_node_with_preset("Camera", &["Camera3D"], NodeDimension::D3)
            .unwrap();

        let names: Vec<String> = state
            .snapshot()
            .scene_nodes
            .iter()
            .map(|node| node.name.clone())
            .collect();
        assert!(names.contains(&"Camera".to_string()));
        assert!(names.contains(&"Camera 2".to_string()));
    }

    #[test]
    fn create_preset_node_rejects_unknown_component_without_mutating() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_component_manifest(preset_test_manifest());

        let result = state.create_scene_node_with_preset(
            "Broken",
            &["Camera3D", "NotAComponent"],
            NodeDimension::D3,
        );
        assert!(matches!(
            result,
            Err(EditorStateError::UnknownComponent(name)) if name == "NotAComponent"
        ));
        // Nothing created, nothing pushed onto the undo stack.
        assert_eq!(state.snapshot().scene_nodes.len(), 0);
        assert!(!state.snapshot().can_undo);
    }

    // -- Dimension-aware node creation and reparent ------------------------
    //
    // The engine (`acacia_node::load`) treats `transform_2d.is_some()` as the 2D
    // marker and rejects any parent/child edge whose dimensions differ
    // (`MixedDimensionHierarchy`). The viewport's in-memory reload runs that
    // exact check, so a scene the editor produces must keep every edge
    // dimensionally consistent. These tests use the engine loader itself as the
    // oracle: they strip components (the bare node world has no descriptors for
    // them) and load the produced hierarchy, asserting the dimension rule
    // accepts the edges just as the live viewport would.

    /// Prove the engine's dimensional-hierarchy rule accepts every parent/child
    /// edge the editor produced. The loader (`load_node_file_into_world_with_sources`)
    /// requires exactly one root, which is an orthogonal constraint to the
    /// dimension rule under test, so each root subtree is re-parented under a
    /// dimension-matching synthetic root and loaded on its own. Because subtrees
    /// are dimensionally uniform, this exercises `validate_dimensional_hierarchy`
    /// on every real edge without the single-root constraint masking the result.
    /// Components/scripts are stripped because the bare world registers no
    /// descriptors for them; transforms and parent edges (all the dimension
    /// check reads) are preserved.
    fn assert_scene_loads_into_node_world(state: &EditorState) {
        use acacia_app::App;
        use acacia_node::{load_node_file_into_world_with_sources, NodeData, NodePlugin};

        let mut node_file = state.to_node_file().expect("scene serializes");
        for node in &mut node_file.nodes {
            node.components = toml::Table::new();
            node.scripts = toml::Table::new();
        }

        let roots: Vec<Uuid> = node_file
            .nodes
            .iter()
            .filter(|node| node.parent.is_none())
            .map(|node| node.id)
            .collect();

        for root_id in roots {
            // Collect this root's subtree (root + all transitive descendants).
            let mut subtree_ids: HashSet<Uuid> = HashSet::new();
            subtree_ids.insert(root_id);
            loop {
                let added: Vec<Uuid> = node_file
                    .nodes
                    .iter()
                    .filter(|node| {
                        node.parent.is_some_and(|p| subtree_ids.contains(&p))
                            && !subtree_ids.contains(&node.id)
                    })
                    .map(|node| node.id)
                    .collect();
                if added.is_empty() {
                    break;
                }
                subtree_ids.extend(added);
            }

            let mut subtree: Vec<NodeData> = node_file
                .nodes
                .iter()
                .filter(|node| subtree_ids.contains(&node.id))
                .cloned()
                .collect();

            // A synthetic root matching the subtree's dimension keeps the file
            // single-rooted without introducing a mixed-dimension edge.
            let root_node = subtree
                .iter()
                .find(|node| node.id == root_id)
                .expect("subtree contains its root");
            let synthetic_id = Uuid::new_v4();
            let synthetic_is_2d = root_node.transform_2d.is_some();
            let synthetic_transform_2d = if synthetic_is_2d {
                Some(Transform2DData::default())
            } else {
                None
            };
            let synthetic_transform_3d = if synthetic_is_2d {
                None
            } else {
                Some(Transform3DData::default())
            };
            for node in &mut subtree {
                if node.id == root_id {
                    node.parent = Some(synthetic_id);
                }
            }
            subtree.insert(
                0,
                NodeData {
                    id: synthetic_id,
                    name: "SyntheticRoot".to_string(),
                    order: 0,
                    parent: None,
                    dimension: None,
                    transform_3d: synthetic_transform_3d,
                    transform_2d: synthetic_transform_2d,
                    components: toml::Table::new(),
                    scripts: toml::Table::new(),
                    instance: None,
                    overrides: None,
                },
            );

            let single_root_file = NodeFile {
                header: node_file.header.clone(),
                nodes: subtree,
            };

            let mut app = App::new();
            app.add_plugin(NodePlugin);
            load_node_file_into_world_with_sources(&mut app.world, &single_root_file)
                .unwrap_or_else(|err| {
                    panic!("engine should accept the editor scene, but rejected it: {err}")
                });
        }
    }

    fn dimension_preset_state() -> EditorState {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_component_manifest(preset_test_manifest());
        state
    }

    #[test]
    fn create_2d_preset_under_2d_selection_parents_and_revalidates() {
        let mut state = dimension_preset_state();
        // Seed a 2D root and select it.
        let parent_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(parent_id.clone(), "Sprite Root")
            .with_transform_2d(Transform2DData::default())]);
        state.select_node(&parent_id);

        let child_id = state
            .create_scene_node_with_preset("Camera 2D", &["Camera2D"], NodeDimension::D2)
            .expect("2D preset creates under a 2D parent");

        let child = state
            .scene_nodes
            .iter()
            .find(|node| node.id == child_id)
            .expect("created child exists");
        assert_eq!(child.parent_id.as_deref(), Some(parent_id.as_str()));
        assert!(
            child.transform_2d.is_some(),
            "2D preset must carry transform_2d"
        );
        assert_eq!(child.dimension(), NodeDimension::D2);
        // The engine loader accepts the resulting scene.
        assert_scene_loads_into_node_world(&state);
    }

    #[test]
    fn create_2d_preset_under_3d_selection_falls_back_to_top_level() {
        let mut state = dimension_preset_state();
        let parent_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(parent_id.clone(), "Mesh Root")]);
        state.select_node(&parent_id);

        let child_id = state
            .create_scene_node_with_preset("Camera 2D", &["Camera2D"], NodeDimension::D2)
            .expect("2D preset under a 3D parent falls back to top level");

        let child = state
            .scene_nodes
            .iter()
            .find(|node| node.id == child_id)
            .expect("created child exists");
        assert!(
            child.parent_id.is_none(),
            "a 2D node must not parent under a 3D selection"
        );
        assert_eq!(child.dimension(), NodeDimension::D2);
        assert_scene_loads_into_node_world(&state);
    }

    #[test]
    fn create_3d_preset_under_2d_selection_falls_back_to_top_level() {
        let mut state = dimension_preset_state();
        let parent_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(parent_id.clone(), "Sprite Root")
            .with_transform_2d(Transform2DData::default())]);
        state.select_node(&parent_id);

        let child_id = state
            .create_scene_node_with_preset("Camera", &["Camera3D"], NodeDimension::D3)
            .expect("3D preset under a 2D parent falls back to top level");

        let child = state
            .scene_nodes
            .iter()
            .find(|node| node.id == child_id)
            .expect("created child exists");
        assert!(
            child.parent_id.is_none(),
            "a 3D node must not parent under a 2D selection"
        );
        assert_eq!(child.dimension(), NodeDimension::D3);
        assert_scene_loads_into_node_world(&state);
    }

    #[test]
    fn plain_create_under_2d_parent_inherits_dimension_with_mapped_transform() {
        let mut state = dimension_preset_state();
        let parent_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(parent_id.clone(), "Sprite Root")
            .with_transform_2d(Transform2DData::default())]);
        // Supply an explicit 3D transform: position (3,4,9), a quarter-turn about
        // +Z, scale (2,5,7). The 2D mapping drops z, takes x/y position and
        // scale, and reads the Z-angle from the quaternion.
        let angle = std::f32::consts::FRAC_PI_2;
        let (sin_half, cos_half) = (angle / 2.0).sin_cos();
        let child_id = state
            .create_scene_node_with_options(
                Some("Child"),
                Some(&parent_id),
                Some((
                    [3.0, 4.0, 9.0],
                    [0.0, 0.0, sin_half, cos_half],
                    [2.0, 5.0, 7.0],
                )),
            )
            .expect("plain create under a 2D parent succeeds");

        let child = state
            .scene_nodes
            .iter()
            .find(|node| node.id == child_id)
            .expect("created child exists");
        assert_eq!(child.parent_id.as_deref(), Some(parent_id.as_str()));
        let t2d = child
            .transform_2d
            .as_ref()
            .expect("inherited 2D node carries transform_2d");
        assert_eq!(t2d.position, [3.0, 4.0]);
        assert_eq!(t2d.scale, [2.0, 5.0]);
        assert!(
            (t2d.rotation - angle).abs() < 1.0e-4,
            "Z-angle should map to the 2D rotation, got {}",
            t2d.rotation
        );
        assert_scene_loads_into_node_world(&state);
    }

    #[test]
    fn plain_create_at_top_level_stays_3d() {
        let mut state = dimension_preset_state();
        // No nodes, no selection: a top-level create keeps the historical 3D
        // default so existing callers and tests are unaffected.
        let node_id = state
            .create_scene_node_with_options(Some("Solo"), None, None)
            .expect("top-level create succeeds");
        let node = state
            .scene_nodes
            .iter()
            .find(|node| node.id == node_id)
            .expect("created node exists");
        assert!(node.parent_id.is_none());
        assert_eq!(node.dimension(), NodeDimension::D3);
        assert!(node.transform_2d.is_none());
    }

    #[test]
    fn reparent_across_dimensions_is_rejected_without_mutation() {
        let mut state = dimension_preset_state();
        let parent_3d = Uuid::new_v4().to_string();
        let child_2d = Uuid::new_v4().to_string();
        // A 2D root and a separate 3D root (multiple roots of different
        // dimensions are legal).
        state.set_scene_nodes(vec![
            SceneNode::new(parent_3d.clone(), "Mesh Root"),
            SceneNode::new(child_2d.clone(), "Sprite Root")
                .with_transform_2d(Transform2DData::default()),
        ]);
        let before = state.scene_nodes.clone();
        let console_before = state.console_entries.len();

        let result = state.reparent_node(&child_2d, Some(&parent_3d));

        assert!(matches!(
            result,
            Err(EditorStateError::MixedDimensionReparent { ref child, .. }) if *child == child_2d
        ));
        // No mutation: scene is byte-identical and nothing was pushed onto undo.
        assert_eq!(state.scene_nodes, before);
        assert!(!state.snapshot().can_undo);
        // A console warning was emitted.
        assert!(
            state.console_entries.len() > console_before,
            "reparent rejection should log a console warning"
        );
        let last = state.console_entries.last().expect("console entry present");
        assert!(
            last.message.contains("2D")
                && last.message.contains("3D")
                && last.message.to_lowercase().contains("cannot reparent"),
            "warning should explain the dimension mismatch, got: {}",
            last.message
        );
    }

    #[test]
    fn move_node_across_dimensions_is_rejected_without_mutation() {
        let mut state = dimension_preset_state();
        let parent_3d = Uuid::new_v4().to_string();
        let child_2d = Uuid::new_v4().to_string();
        // A 3D root and a separate 2D root (multiple roots of different
        // dimensions are legal). The hierarchy drag-drop path reaches
        // `move_node` directly, so it must reject a mixed-dimension drop too.
        state.set_scene_nodes(vec![
            SceneNode::new(parent_3d.clone(), "Mesh Root"),
            SceneNode::new(child_2d.clone(), "Sprite Root")
                .with_transform_2d(Transform2DData::default()),
        ]);
        let before = state.scene_nodes.clone();
        let console_before = state.console_entries.len();

        // Drop the 2D node inside the 3D parent via the drag-drop entry point.
        let result = state.move_node(&child_2d, &parent_3d, DropPosition::Inside);

        assert!(matches!(
            result,
            Err(EditorStateError::MixedDimensionReparent { ref child, .. }) if *child == child_2d
        ));
        // No mutation: scene is byte-identical and nothing was pushed onto undo.
        assert_eq!(state.scene_nodes, before);
        assert!(!state.snapshot().can_undo);
        // A console warning was emitted explaining the mismatch.
        assert!(
            state.console_entries.len() > console_before,
            "move rejection should log a console warning"
        );
        let last = state.console_entries.last().expect("console entry present");
        assert!(
            last.message.contains("2D")
                && last.message.contains("3D")
                && last.message.to_lowercase().contains("cannot reparent"),
            "warning should explain the dimension mismatch, got: {}",
            last.message
        );
    }

    #[test]
    fn move_node_within_same_dimension_still_succeeds() {
        let mut state = dimension_preset_state();
        let parent_3d = Uuid::new_v4().to_string();
        let other_3d = Uuid::new_v4().to_string();
        // Two 3D roots: dropping one inside the other is a same-dimension move
        // and must remain legal after the guard is added.
        state.set_scene_nodes(vec![
            SceneNode::new(parent_3d.clone(), "Mesh Root"),
            SceneNode::new(other_3d.clone(), "Other Root"),
        ]);

        let result = state.move_node(&other_3d, &parent_3d, DropPosition::Inside);

        assert!(result.is_ok(), "same-dimension move should succeed");
        let moved = state
            .scene_nodes
            .iter()
            .find(|node| node.id == other_3d)
            .expect("moved node exists");
        assert_eq!(moved.parent_id.as_deref(), Some(parent_3d.as_str()));
        assert!(state.snapshot().can_undo);
        assert_scene_loads_into_node_world(&state);
    }

    #[test]
    fn set_script_enabled_on_node_is_undoable_and_hidden_from_fields() {
        let (mut state, node_id) = scene_with_script_behaviors(&["Game.SampleBehaviour"]);
        state
            .attach_script_to_node(&node_id, "SampleBehaviour")
            .unwrap();

        state
            .set_script_enabled_on_node(&node_id, "SampleBehaviour", false)
            .unwrap();

        let node_file = state.to_node_file().unwrap();
        let script = node_file.nodes[0].scripts["SampleBehaviour"]
            .as_table()
            .expect("script table");
        assert!(!script_table_enabled(script));
        assert!(script.contains_key(SCRIPT_METADATA_TABLE));

        let snapshot = state.snapshot();
        let section = snapshot
            .inspector_sections
            .iter()
            .find(|section| section.component == "SampleBehaviour")
            .expect("script section");
        assert!(!section.enabled);
        assert!(!snapshot.inspector_fields.iter().any(|field| {
            field.group == "SampleBehaviour" && field.name == SCRIPT_METADATA_TABLE
        }));

        state.undo();

        let node_file = state.to_node_file().unwrap();
        let script = node_file.nodes[0].scripts["SampleBehaviour"]
            .as_table()
            .expect("script table");
        assert!(script_table_enabled(script));
        assert!(!script.contains_key(SCRIPT_METADATA_TABLE));
    }

    #[test]
    fn attach_script_to_missing_node_is_rejected() {
        let (mut state, _node_id) = scene_with_script_behaviors(&["Game.SampleBehaviour"]);

        let result = state.attach_script_to_node("does-not-exist", "SampleBehaviour");
        assert!(matches!(result, Err(EditorStateError::InvalidNodeId(_))));
    }

    #[test]
    fn detach_script_rejects_unattached_script() {
        let (mut state, node_id) = scene_with_script_behaviors(&["Game.SampleBehaviour"]);

        let result = state.detach_script_from_node(&node_id, "Ghost");
        assert!(matches!(
            result,
            Err(EditorStateError::UnknownScript { script }) if script == "Ghost"
        ));
    }

    #[test]
    fn attachable_scripts_lists_unattached_compiled_behaviors() {
        let (mut state, node_id) = scene_with_script_behaviors(&["Game.Alpha", "Game.Beta"]);

        assert_eq!(
            state.attachable_scripts(&node_id),
            vec!["Game.Alpha".to_string(), "Game.Beta".to_string()]
        );

        state.attach_script_to_node(&node_id, "Alpha").unwrap();
        assert_eq!(
            state.attachable_scripts(&node_id),
            vec!["Game.Beta".to_string()]
        );
    }

    #[test]
    fn node_selection_updates_selection_inspector_and_console() {
        let mut state = EditorState::default();
        state.set_scene_nodes(vec![SceneNode::new("node-1", "Camera")
            .with_inspector_fields(vec![InspectorField::new(
                "Transform",
                "Position",
                "0, 1, 2",
            )])]);

        state.select_node("node-1");
        let snapshot = state.snapshot();

        assert_eq!(snapshot.selected_node_id, "node-1");
        assert!(snapshot.selected_asset_id.is_empty());
        assert_eq!(snapshot.inspector_fields[0].name, "Position");
        assert_eq!(snapshot.viewport_status, "Selected node: Camera");
        assert_eq!(snapshot.console_entries.len(), 1);
        assert!(snapshot.can_undo);
        assert_eq!(snapshot.undo_label, "Select node Camera");
    }

    #[test]
    fn asset_selection_populates_inspector_sections_from_asset_fields() {
        let mut state = EditorState::default();
        state.set_assets(vec![AssetEntry::new(
            "asset-1",
            "hero.png",
            "Texture2D",
            "textures/hero.png",
        )
        .with_inspector_fields(vec![
            InspectorField::new("Asset", "Id", "asset-1"),
            InspectorField::new("Asset", "Kind", "Texture2D"),
            InspectorField::new("Import", "State", "Imported"),
        ])]);

        state.select_asset("asset-1");
        let snapshot = state.snapshot();

        assert!(snapshot.selected_node_id.is_empty());
        assert_eq!(snapshot.selected_asset_id, "asset-1");
        assert_eq!(
            snapshot
                .inspector_sections
                .iter()
                .map(|section| section.title.as_str())
                .collect::<Vec<_>>(),
            vec!["Asset", "Import"]
        );
        assert_eq!(snapshot.inspector_sections[0].fields.len(), 2);
        assert_eq!(snapshot.inspector_sections[1].fields[0].name, "State");
    }

    #[test]
    fn intrinsic_transform_rows_are_editable_with_field_keys() {
        let mut state = EditorState::default();
        state.set_scene_nodes(vec![SceneNode::new("node-1", "Player")]);
        state.select_node("node-1");
        let fields = state.snapshot().inspector_fields;

        // The three Transform rows opt in to inline editing with stable keys.
        for (name, key) in [
            ("Position", "position"),
            ("Rotation", "rotation"),
            ("Scale", "scale"),
        ] {
            let row = fields
                .iter()
                .find(|field| field.group == "Transform" && field.name == name)
                .unwrap_or_else(|| panic!("missing Transform/{name} row"));
            assert!(row.editable, "Transform/{name} should be editable");
            assert_eq!(row.field_key, key);
        }

        // Intrinsic Node rows stay read-only with no key.
        for row in fields.iter().filter(|field| field.group == "Node") {
            assert!(!row.editable, "Node/{} should stay read-only", row.name);
            assert!(row.field_key.is_empty());
        }
    }

    #[test]
    fn asset_selection_clears_node_selection() {
        let mut state = EditorState::default();
        state.set_scene_nodes(vec![SceneNode::new("node-1", "Camera")]);
        state.set_assets(vec![AssetEntry::new(
            "asset-1",
            "main.acacia",
            "Node File",
            "assets/scenes/main.acacia",
        )]);

        state.select_node("node-1");
        state.select_asset("asset-1");
        let snapshot = state.snapshot();

        assert_eq!(snapshot.selected_asset_id, "asset-1");
        assert!(snapshot.selected_node_id.is_empty());
        assert_eq!(snapshot.viewport_status, "Selected asset: main.acacia");
    }

    #[test]
    fn tool_activation_changes_tool_and_can_clear_console() {
        let mut state = EditorState::default();

        state.activate_tool("move");
        let snapshot = state.snapshot();

        assert_eq!(snapshot.active_tool, EditorTool::Move);
        assert_eq!(snapshot.console_entries.len(), 1);

        state.clear_console();
        assert!(state.snapshot().console_entries.is_empty());
    }

    #[test]
    fn selection_commands_support_undo_and_redo() {
        let mut state = EditorState::default();
        state.set_scene_nodes(vec![SceneNode::new("node-1", "Camera")]);
        state.set_assets(vec![AssetEntry::new(
            "asset-1",
            "main.acacia",
            "Node File",
            "assets/scenes/main.acacia",
        )]);

        state.select_node("node-1");
        state.select_asset("asset-1");
        state.undo();
        let undo_snapshot = state.snapshot();

        assert_eq!(undo_snapshot.selected_node_id, "node-1");
        assert!(undo_snapshot.selected_asset_id.is_empty());
        assert!(undo_snapshot.can_redo);
        assert_eq!(undo_snapshot.redo_label, "Select asset main.acacia");

        state.redo();
        let redo_snapshot = state.snapshot();

        assert_eq!(redo_snapshot.selected_asset_id, "asset-1");
        assert!(redo_snapshot.selected_node_id.is_empty());
    }

    #[test]
    fn tool_commands_support_undo_and_redo() {
        let mut state = EditorState::default();

        state.activate_tool("move");
        state.undo();

        assert_eq!(state.snapshot().active_tool, EditorTool::Select);

        state.redo();

        assert_eq!(state.snapshot().active_tool, EditorTool::Move);
    }

    #[test]
    fn replacing_scene_data_clears_history() {
        let mut state = EditorState::default();
        state.set_scene_nodes(vec![SceneNode::new("node-1", "Camera")]);
        state.select_node("node-1");

        state.set_scene_nodes(vec![SceneNode::new("node-2", "Light")]);
        let snapshot = state.snapshot();

        assert!(snapshot.selected_node_id.is_empty());
        assert!(!snapshot.can_undo);
        assert!(!snapshot.can_redo);
    }

    #[test]
    fn replacing_asset_data_clears_history() {
        let mut state = EditorState::default();
        state.set_assets(vec![AssetEntry::new(
            "asset-1",
            "main.acacia",
            "Node File",
            "assets/scenes/main.acacia",
        )]);
        state.select_asset("asset-1");

        state.set_assets(vec![AssetEntry::new(
            "asset-2",
            "player.cs",
            "Script",
            "src/player.cs",
        )]);
        let snapshot = state.snapshot();

        assert!(snapshot.selected_asset_id.is_empty());
        assert!(!snapshot.can_undo);
        assert!(!snapshot.can_redo);
    }

    #[test]
    fn component_fields_render_labeled_schema_rows_and_hide_internal_fields() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_component_manifest(audio_listener_manifest());
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![audio_listener_node(&node_id)]);
        state.select_node(&node_id);

        let fields = state.snapshot().inspector_fields;
        let volume = fields
            .iter()
            .find(|field| field.group == "Audio Listener" && field.name == "Volume")
            .expect("volume row should be present");
        assert_eq!(volume.value, "1");

        // A field with no stored value still appears (empty since it has no default).
        assert!(fields
            .iter()
            .any(|field| field.group == "Audio Listener" && field.name == "Spatial"));
        assert!(fields
            .iter()
            .any(|field| field.group == "Audio Listener" && field.name == "Mode"));

        // The hidden field never appears.
        assert!(!fields
            .iter()
            .any(|field| field.name == "Internal Gain" || field.name == "internalGain"));

        // Component rows are inserted before the Scripts group (none here, so at the end,
        // after the base Node/Transform rows).
        let first_component = fields
            .iter()
            .position(|field| field.group == "Audio Listener")
            .unwrap();
        assert!(first_component >= 6);
    }

    #[test]
    fn component_rows_carry_type_appropriate_editor_metadata() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_component_manifest(typed_component_manifest());
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![typed_component_node(&node_id)]);
        state.select_node(&node_id);

        let fields = state.snapshot().inspector_fields;
        let row = |label: &str| {
            fields
                .iter()
                .find(|field| field.group == "Typed Sample" && field.name == label)
                .unwrap_or_else(|| panic!("missing Typed Sample/{label} row"))
                .clone()
        };

        let enabled = row("Enabled");
        assert_eq!(enabled.editor_kind, "bool");
        assert!(enabled.editable);
        assert_eq!(enabled.component, "TypedSample");
        assert_eq!(enabled.field_key, "enabled");
        assert!(enabled.enum_variants.is_empty());

        let mode = row("Display Mode");
        assert_eq!(mode.editor_kind, "enum");
        assert!(mode.editable);
        assert_eq!(mode.component, "TypedSample");
        // Routing key is the field NAME even though the display label differs.
        assert_eq!(mode.field_key, "mode");
        assert_eq!(mode.enum_variants, vec!["Linear", "Smooth"]);
        // The displayed value must equal a bare variant so the ComboBox matches.
        assert_eq!(mode.value, "Smooth");

        let gain = row("Gain");
        assert_eq!(gain.editor_kind, "text");
        assert!(gain.editable);
        assert_eq!(gain.field_key, "gain");

        let uv = row("UV");
        assert_eq!(uv.editor_kind, "vec2");
        assert!(uv.editable);
        assert_eq!(uv.field_key, "uv");
        assert_eq!(uv.value, "0.25, 0.75");

        let offset = row("Offset");
        assert_eq!(offset.editor_kind, "vec3");
        assert!(offset.editable);
        assert_eq!(offset.field_key, "offset");
        assert_eq!(offset.value, "1, 2, 3");

        let bounds = row("Bounds");
        assert_eq!(bounds.editor_kind, "vec4");
        assert!(bounds.editable);
        assert_eq!(bounds.field_key, "bounds");
        assert_eq!(bounds.value, "1, 2, 3, 4");

        let orientation = row("Orientation");
        assert_eq!(orientation.editor_kind, "quat");
        assert!(orientation.editable);
        assert_eq!(orientation.field_key, "orientation");
        assert_eq!(orientation.value, "0, 0, 0, 1");

        // An array of an editable element type expands into a header row; the
        // fixture stores no `samples` value, so the count is 0 with no element
        // rows. The header is editable (structural ops) and keeps the field name.
        let samples = row("Samples");
        assert_eq!(samples.editor_kind, "array-header");
        assert!(samples.editable);
        assert_eq!(samples.field_key, "samples");
        assert_eq!(samples.value, "0");
        assert_eq!(samples.array_index, -1);
        assert!(
            !fields
                .iter()
                .any(|field| field.group == "Typed Sample" && field.name == "[0]"),
            "empty array emits no element rows"
        );

        // A nested array (Array<Array<U32>>) is not inline-editable, so it keeps
        // the single read-only summary row with no header/element expansion.
        let indices = row("Indices");
        assert_eq!(indices.editor_kind, "none");
        assert!(!indices.editable);
        assert_eq!(indices.field_key, "indices");
        assert_eq!(indices.array_index, -1);

        let tint = row("Tint");
        assert_eq!(tint.editor_kind, "color");
        assert!(tint.editable);
        assert_eq!(tint.component, "TypedSample");
        assert_eq!(tint.field_key, "tint");
        assert!(tint.enum_variants.is_empty());
        assert_eq!(tint.value, "0.2, 0.4, 0.6, 1");

        let texture = row("Texture");
        assert_eq!(texture.editor_kind, "asset");
        assert!(texture.editable);
        assert_eq!(texture.component, "TypedSample");
        assert_eq!(texture.field_key, "texture");
        assert!(texture.enum_variants.is_empty());
        assert_eq!(texture.value, "11111111-1111-1111-1111-111111111111");

        let target = row("Target");
        assert_eq!(target.editor_kind, "node");
        assert!(target.editable);
        assert_eq!(target.component, "TypedSample");
        assert_eq!(target.field_key, "target");
        assert!(target.enum_variants.is_empty());
        assert_eq!(target.value, "22222222-2222-2222-2222-222222222222");

        // A Transform row stays text-kind with transform routing (empty component).
        let position = fields
            .iter()
            .find(|field| field.group == "Transform" && field.name == "Position")
            .expect("missing Transform/Position row");
        assert_eq!(position.editor_kind, "text");
        assert!(position.component.is_empty());
        assert_eq!(position.field_key, "position");
    }

    /// A node whose TypedSample component carries populated `samples` (Array<F32>)
    /// and `waypoints` (Array<Vec3>) arrays.
    fn typed_array_node(id: &str) -> SceneNode {
        let mut node = typed_component_node(id);
        let table = node
            .components
            .get_mut("TypedSample")
            .and_then(toml::Value::as_table_mut)
            .unwrap();
        table.insert(
            "samples".to_string(),
            toml::Value::Array(vec![
                toml::Value::Float(0.5),
                toml::Value::Float(1.5),
                toml::Value::Float(2.5),
            ]),
        );
        table.insert(
            "waypoints".to_string(),
            toml::Value::Array(vec![
                toml::Value::Array(vec![
                    toml::Value::Float(1.0),
                    toml::Value::Float(2.0),
                    toml::Value::Float(3.0),
                ]),
                toml::Value::Array(vec![
                    toml::Value::Float(4.0),
                    toml::Value::Float(5.0),
                    toml::Value::Float(6.0),
                ]),
            ]),
        );
        node
    }

    fn typed_array_state(node_id: &str) -> EditorState {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_component_manifest(typed_component_manifest());
        state.set_scene_nodes(vec![typed_array_node(node_id)]);
        state.select_node(node_id);
        state
    }

    #[test]
    fn scalar_array_expands_into_header_and_element_rows() {
        let node_id = Uuid::from_u128(0x1).to_string();
        let state = typed_array_state(&node_id);
        let fields = state.snapshot().inspector_fields;
        let typed = |label: &str| {
            fields
                .iter()
                .find(|field| field.group == "Typed Sample" && field.name == label)
                .unwrap_or_else(|| panic!("missing Typed Sample/{label} row"))
        };

        // Header row: count as value, "array-header" kind, editable, field name.
        let header = typed("Samples");
        assert_eq!(header.editor_kind, "array-header");
        assert!(header.editable);
        assert_eq!(header.field_key, "samples");
        assert_eq!(header.value, "3");
        assert_eq!(header.array_index, -1);
        assert_eq!(header.component, "TypedSample");

        // One editable text row per element, keyed `samples[i]`, value formatted
        // like a top-level F32 field.
        for (index, expected) in ["0.5", "1.5", "2.5"].iter().enumerate() {
            let element = typed(&format!("[{index}]"));
            assert_eq!(element.editor_kind, "text");
            assert!(element.editable);
            assert_eq!(element.field_key, format!("samples[{index}]"));
            assert_eq!(element.value, *expected);
            assert_eq!(element.array_index, index as i32);
            assert_eq!(element.component, "TypedSample");
            assert!(!element.is_overridden);
        }
    }

    #[test]
    fn composite_array_elements_format_like_top_level_fields() {
        let node_id = Uuid::from_u128(0x1).to_string();
        let state = typed_array_state(&node_id);
        let fields = state.snapshot().inspector_fields;

        // Build the same rows a top-level Vec3 field would emit so the element
        // value formatting is verified against the canonical formatter.
        let waypoints: Vec<_> = fields
            .iter()
            .filter(|field| field.field_key.starts_with("waypoints"))
            .collect();
        assert_eq!(waypoints[0].editor_kind, "array-header");
        assert_eq!(waypoints[0].value, "2");

        let first = fields
            .iter()
            .find(|field| field.field_key == "waypoints[0]")
            .unwrap();
        assert_eq!(first.editor_kind, "vec3");
        assert!(first.editable);
        assert_eq!(first.array_index, 0);
        assert_eq!(first.value, "1, 2, 3");
        let second = fields
            .iter()
            .find(|field| field.field_key == "waypoints[1]")
            .unwrap();
        assert_eq!(second.value, "4, 5, 6");
        assert_eq!(second.array_index, 1);
    }

    #[test]
    fn empty_array_emits_only_a_header_row() {
        let node_id = Uuid::from_u128(0x1).to_string();
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_component_manifest(typed_component_manifest());
        // `typed_component_node` stores no `samples` value at all.
        state.set_scene_nodes(vec![typed_component_node(&node_id)]);
        state.select_node(&node_id);

        let fields = state.snapshot().inspector_fields;
        let samples: Vec<_> = fields
            .iter()
            .filter(|field| field.field_key == "samples" || field.name == "[0]")
            .collect();
        assert_eq!(samples.len(), 1, "only the header row is present");
        assert_eq!(samples[0].editor_kind, "array-header");
        assert_eq!(samples[0].value, "0");
    }

    #[test]
    fn instance_member_array_stays_a_single_summary_row() {
        let path = "prefab://typed";
        let mut state = EditorState::default();
        state.set_component_manifest(typed_component_manifest());
        state
            .prefab_sources
            .insert(path.to_string(), typed_prefab_file(100.0));
        attach_scene_document(&mut state);
        let id = state.instantiate_node_asset(path, None).unwrap();

        // The instance is a prefab member (tracked in `expansion`), so its array
        // fields must not expand even though their element type is editable.
        assert!(state.expansion.contains_key(&id));
        let fields = state.snapshot().inspector_fields;
        let samples = fields
            .iter()
            .find(|field| field.field_key == "samples")
            .expect("samples row present");
        assert_eq!(samples.editor_kind, "none");
        assert!(!samples.editable);
        assert!(
            !fields
                .iter()
                .any(|field| field.field_key == "samples[0]" || field.name == "[0]"),
            "instance arrays emit no element rows"
        );
    }

    #[test]
    fn mutate_node_component_array_edits_a_non_selected_node_and_records_undo() {
        let target_id = Uuid::from_u128(0x1).to_string();
        let other_id = Uuid::from_u128(0x2).to_string();
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_component_manifest(typed_component_manifest());
        state.set_scene_nodes(vec![
            typed_array_node(&target_id),
            SceneNode::new(&other_id, "Other"),
        ]);
        // Select a DIFFERENT node; the mutation must target `target_id` directly.
        state.select_node(&other_id);

        let array_len = |state: &EditorState| {
            state
                .scene_nodes
                .iter()
                .find(|node| node.id == target_id)
                .unwrap()
                .components["TypedSample"]
                .as_table()
                .unwrap()["samples"]
                .as_array()
                .unwrap()
                .len()
        };

        assert_eq!(array_len(&state), 3);
        state
            .mutate_node_component_array(
                &target_id,
                "TypedSample",
                "samples",
                ComponentArrayOp::Insert,
            )
            .unwrap();
        assert_eq!(array_len(&state), 4);
        // The selection is untouched by the node-id variant.
        assert_eq!(state.selected_node_id, other_id);
        assert!(state.snapshot().can_undo);

        state
            .mutate_node_component_array(
                &target_id,
                "TypedSample",
                "samples",
                ComponentArrayOp::Remove(0),
            )
            .unwrap();
        assert_eq!(array_len(&state), 3);

        state
            .mutate_node_component_array(
                &target_id,
                "TypedSample",
                "samples",
                ComponentArrayOp::Move { from: 0, to: 2 },
            )
            .unwrap();
        assert_eq!(array_len(&state), 3);

        // Undo unwinds the move, then the remove, then the insert.
        state.undo();
        assert_eq!(array_len(&state), 3);
        state.undo();
        assert_eq!(array_len(&state), 4);
        state.undo();
        assert_eq!(array_len(&state), 3);
    }

    #[test]
    fn mutate_selected_node_component_array_delegates_to_the_node_variant() {
        let node_id = Uuid::from_u128(0x1).to_string();
        let mut state = typed_array_state(&node_id);

        state
            .mutate_selected_node_component_array(
                "TypedSample",
                "samples",
                ComponentArrayOp::Insert,
            )
            .unwrap();
        let header = state
            .snapshot()
            .inspector_fields
            .into_iter()
            .find(|field| field.field_key == "samples")
            .unwrap();
        assert_eq!(header.value, "4", "selected delegation appended an element");
    }

    #[test]
    fn element_edit_is_reflected_in_the_expanded_rows() {
        let node_id = Uuid::from_u128(0x1).to_string();
        let mut state = typed_array_state(&node_id);

        // Edit element 1 through the nested write path on a non-selected-bound
        // call; the next snapshot's `samples[1]` row carries the new value.
        state
            .set_node_component_field(&node_id, "TypedSample", "samples[1]", "9.0")
            .unwrap();
        let element = state
            .snapshot()
            .inspector_fields
            .into_iter()
            .find(|field| field.field_key == "samples[1]")
            .unwrap();
        assert_eq!(element.value, "9");
        assert_eq!(element.array_index, 1);
    }

    #[test]
    fn component_field_edit_is_undoable_and_round_trips_to_node_file() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_component_manifest(audio_listener_manifest());
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![audio_listener_node(&node_id)]);
        state.select_node(&node_id);

        state
            .set_selected_node_component_field("AudioListener", "volume", "0.5")
            .unwrap();
        let edited = state.snapshot();
        let volume = edited
            .inspector_fields
            .iter()
            .find(|field| field.group == "Audio Listener" && field.name == "Volume")
            .unwrap();
        assert_eq!(volume.value, "0.5");
        assert!(edited.can_undo);

        let node_file = state.to_node_file().unwrap();
        let stored = node_file.nodes[0]
            .components
            .get("AudioListener")
            .and_then(toml::Value::as_table)
            .and_then(|table| table.get("volume"))
            .and_then(toml::Value::as_float)
            .unwrap();
        assert_eq!(stored, 0.5);

        state.undo();
        let restored = state.snapshot();
        let volume = restored
            .inspector_fields
            .iter()
            .find(|field| field.group == "Audio Listener" && field.name == "Volume")
            .unwrap();
        assert_eq!(volume.value, "1");
    }

    #[test]
    fn component_field_edit_to_current_value_is_noop() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_component_manifest(audio_listener_manifest());
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![audio_listener_node(&node_id)]);
        state.select_node(&node_id);
        // Selection pushes a command; resetting the nodes clears history (the matching id
        // keeps the selection) so the no-op assertion below is precise.
        state.set_scene_nodes(vec![audio_listener_node(&node_id)]);

        let result = state.set_selected_node_component_field("AudioListener", "volume", "1.0");

        assert!(result.is_ok());
        assert!(!state.snapshot().can_undo);
    }

    #[test]
    fn component_field_edit_rejects_invalid_input_without_mutating() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        state.set_component_manifest(audio_listener_manifest());
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![audio_listener_node(&node_id)]);
        state.select_node(&node_id);

        let invalid = state.set_selected_node_component_field("AudioListener", "volume", "abc");
        assert!(matches!(
            invalid,
            Err(EditorStateError::InvalidComponentInput { .. })
        ));
        let volume = state
            .snapshot()
            .inspector_fields
            .iter()
            .find(|field| field.group == "Audio Listener" && field.name == "Volume")
            .unwrap()
            .value
            .clone();
        assert_eq!(volume, "1");

        let bad_enum = state.set_selected_node_component_field("AudioListener", "mode", "FourD");
        assert!(matches!(
            bad_enum,
            Err(EditorStateError::InvalidComponentInput { .. })
        ));

        let unknown_component = state.set_selected_node_component_field("Missing", "volume", "0.5");
        assert!(matches!(
            unknown_component,
            Err(EditorStateError::UnknownComponent(name)) if name == "Missing"
        ));

        let unknown_field =
            state.set_selected_node_component_field("AudioListener", "missing", "0.5");
        assert!(matches!(
            unknown_field,
            Err(EditorStateError::UnknownComponentField { component, field })
                if component == "AudioListener" && field == "missing"
        ));
    }

    #[test]
    fn component_fields_degrade_to_raw_rows_without_manifest() {
        let mut state = EditorState::default();
        attach_scene_document(&mut state);
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![audio_listener_node(&node_id)]);
        state.select_node(&node_id);

        let fields = state.snapshot().inspector_fields;
        let raw = fields
            .iter()
            .find(|field| field.group == "AudioListener" && field.name == "volume")
            .expect("raw component row should be present");
        assert_eq!(raw.value, "1");
    }

    // -- Project-settings inspector target --------------------------------

    use crate::settings_fields::SettingsCategory;
    use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection};

    fn settings_field(key: &str, label: &str, field_type: SettingsFieldType) -> SettingsFieldDef {
        SettingsFieldDef {
            key: key.to_string(),
            label: label.to_string(),
            field_type,
            tooltip: None,
            range: None,
            variants: None,
        }
    }

    /// A two-section "player"-like category plus a single-field "layers" category
    /// (CSV) so tests exercise both the plain and indexed-CSV row paths.
    fn sample_settings_categories() -> Vec<SettingsCategory> {
        let player = SettingsCategory::new(
            "player",
            "Player",
            SettingsSchema {
                sections: vec![SettingsSection {
                    title: "Window".to_string(),
                    fields: vec![
                        settings_field("default_width", "Default Width", SettingsFieldType::Int),
                        settings_field("vsync", "VSync", SettingsFieldType::Bool),
                    ],
                }],
            },
        );
        let layers = SettingsCategory::new(
            "layers",
            "Layers",
            SettingsSchema {
                sections: vec![SettingsSection {
                    title: "Layers".to_string(),
                    fields: vec![settings_field(
                        "layer_names",
                        "Layer Names",
                        SettingsFieldType::String,
                    )],
                }],
            },
        );
        vec![player, layers]
    }

    fn state_with_settings(project_dir: &std::path::Path) -> EditorState {
        let mut state = EditorState::default();
        state.set_project("Sample", project_dir.to_string_lossy().to_string(), "ready");
        state.set_settings_categories(sample_settings_categories());
        state
    }

    #[test]
    fn project_settings_target_type_and_sections_from_schema() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = state_with_settings(temp.path());
        state.select_project_settings();

        let snapshot = state.snapshot();
        assert_eq!(snapshot.inspector_target_type, "project-settings");
        assert!(snapshot.inspector_target_id.is_empty());

        // One section per category (group = category label), in injection order.
        let titles: Vec<&str> = snapshot
            .inspector_sections
            .iter()
            .map(|section| section.title.as_str())
            .collect();
        assert_eq!(titles, vec!["Player", "Layers"]);
        // No section is named "Asset" (the shell auto-promote guard).
        assert!(!titles.iter().any(|title| *title == "Asset"));

        // The layers category expands into 32 indexed slot rows.
        let layer_rows: Vec<&InspectorField> = snapshot
            .inspector_fields
            .iter()
            .filter(|field| field.group == "Layers")
            .collect();
        assert_eq!(layer_rows.len(), 32);
        assert_eq!(layer_rows[0].field_key, "layers/layer_names[0]");
        assert_eq!(layer_rows[3].field_key, "layers/layer_names[3]");
        // Settings rows carry no component, so they group as non-removable
        // sections, not removable components.
        assert!(layer_rows.iter().all(|field| field.component.is_empty()));
    }

    #[test]
    fn project_settings_value_merges_file_over_default_and_falls_back_when_absent() {
        let temp = tempfile::tempdir().unwrap();
        let settings_dir = temp.path().join("ProjectSettings");
        std::fs::create_dir_all(&settings_dir).unwrap();
        std::fs::write(
            settings_dir.join("player.acaciadata"),
            "default_width = 1280\n",
        )
        .unwrap();

        let mut state = state_with_settings(temp.path());
        state.select_project_settings();
        let fields = state.snapshot().inspector_fields;

        // File value is surfaced.
        let width = fields
            .iter()
            .find(|field| field.field_key == "player/default_width")
            .unwrap();
        assert_eq!(width.value, "1280");
        // Absent key falls back to empty (the schema carries no default).
        let vsync = fields
            .iter()
            .find(|field| field.field_key == "player/vsync")
            .unwrap();
        assert_eq!(vsync.value, "");
    }

    #[test]
    fn selecting_node_after_settings_restores_node_inspector() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = state_with_settings(temp.path());
        attach_scene_document(&mut state);
        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(node_id.clone(), "Player")]);

        state.select_project_settings();
        assert!(state.project_settings_target());

        state.select_node(&node_id);
        assert!(!state.project_settings_target());
        let snapshot = state.snapshot();
        assert_eq!(snapshot.inspector_target_type, "node");
        assert_eq!(snapshot.inspector_target_id, node_id);
    }

    #[test]
    fn settings_target_survives_inspector_refresh() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = state_with_settings(temp.path());
        state.select_project_settings();
        // A second snapshot (a refresh) still renders the settings sections.
        let _ = state.snapshot();
        let snapshot = state.snapshot();
        assert_eq!(snapshot.inspector_target_type, "project-settings");
        assert_eq!(snapshot.inspector_sections.len(), 2);
    }
}

#[cfg(test)]
mod field_path_tests {
    use super::{
        array_at_path, default_toml_for_type, parse_field_path, resolve_leaf_type,
        set_field_path_value,
        FieldPathSeg::{Index, Key},
    };
    use acacia_api_desc::{FieldDescriptor, FieldType};

    #[test]
    fn parse_field_path_handles_keys_indices_and_nesting() {
        assert_eq!(parse_field_path("mesh"), Some(vec![Key("mesh".into())]));
        assert_eq!(
            parse_field_path("waypoints[2]"),
            Some(vec![Key("waypoints".into()), Index(2)])
        );
        assert_eq!(
            parse_field_path("waypoints[2].speed"),
            Some(vec![Key("waypoints".into()), Index(2), Key("speed".into())])
        );
        assert_eq!(
            parse_field_path("a.b.c"),
            Some(vec![Key("a".into()), Key("b".into()), Key("c".into())])
        );
        // Malformed inputs are rejected rather than silently mis-parsed.
        for bad in ["", "[0]", ".x", "a.", "a[x]", "a[1"] {
            assert_eq!(parse_field_path(bad), None, "{bad:?} should not parse");
        }
    }

    #[test]
    fn set_field_path_value_traverses_existing_tables_and_arrays() {
        let speed = |v: f64| {
            let mut t = toml::Table::new();
            t.insert("speed".into(), toml::Value::Float(v));
            toml::Value::Table(t)
        };
        let mut table = toml::Table::new();
        table.insert(
            "waypoints".into(),
            toml::Value::Array(vec![speed(1.0), speed(2.0)]),
        );

        let segs = parse_field_path("waypoints[1].speed").unwrap();
        set_field_path_value(&mut table, &segs, toml::Value::Float(9.0)).unwrap();
        let array = table["waypoints"].as_array().unwrap();
        assert_eq!(array[1]["speed"].as_float(), Some(9.0));
        assert_eq!(array[0]["speed"].as_float(), Some(1.0));

        // Out-of-bounds indices error instead of growing the array.
        let oob = parse_field_path("waypoints[5].speed").unwrap();
        assert!(set_field_path_value(&mut table, &oob, toml::Value::Float(0.0)).is_err());
    }

    #[test]
    fn resolve_leaf_type_walks_an_array_of_structs() {
        let element = FieldType::Table {
            fields: vec![FieldDescriptor::new("speed", "Speed", FieldType::F32)],
        };
        let array_ty = FieldType::Array {
            element: Box::new(element),
        };
        let segs = parse_field_path("waypoints[0].speed").unwrap();
        // Walk from the array field's type, skipping the leading root key.
        let leaf = resolve_leaf_type(&array_ty, &segs[1..]).unwrap();
        assert!(matches!(leaf, FieldType::F32));
        // A key into an array is a shape mismatch.
        let mismatch = parse_field_path("x.y").unwrap();
        assert!(resolve_leaf_type(&array_ty, &mismatch).is_none());
    }

    #[test]
    fn array_at_path_supports_insert_remove_reorder() {
        let mut table = toml::Table::new();
        table.insert(
            "items".to_string(),
            toml::Value::Array(vec![
                toml::Value::Integer(1),
                toml::Value::Integer(2),
                toml::Value::Integer(3),
            ]),
        );
        let segs = parse_field_path("items").unwrap();

        // Remove the middle element.
        array_at_path(&mut table, &segs).unwrap().remove(1);
        let after_remove: Vec<i64> = table["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_integer().unwrap())
            .collect();
        assert_eq!(after_remove, vec![1, 3]);

        // Append a default-typed element, then reorder it to the front.
        array_at_path(&mut table, &segs)
            .unwrap()
            .push(default_toml_for_type(&FieldType::I32));
        {
            let array = array_at_path(&mut table, &segs).unwrap();
            let value = array.remove(array.len() - 1);
            array.insert(0, value);
        }
        let after_ops: Vec<i64> = table["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_integer().unwrap())
            .collect();
        assert_eq!(after_ops, vec![0, 1, 3]);

        // A default for a struct element builds a table of field defaults.
        let table_ty = FieldType::Table {
            fields: vec![FieldDescriptor::new("x", "X", FieldType::F32)],
        };
        let default = default_toml_for_type(&table_ty);
        assert_eq!(default.as_table().unwrap()["x"].as_float(), Some(0.0));
    }
}

#[cfg(test)]
mod selection_tests {
    use super::{EditorState, SceneNode};
    use uuid::Uuid;

    #[test]
    fn select_nodes_tracks_a_set_that_collapses_on_single_select() {
        let a = Uuid::new_v4().to_string();
        let b = Uuid::new_v4().to_string();
        let mut state = EditorState::default();
        state.set_scene_nodes(vec![
            SceneNode::new(a.clone(), "A"),
            SceneNode::new(b.clone(), "B"),
        ]);

        // Multi-select: both tracked, the first is the active node.
        state.select_nodes(&[a.clone(), b.clone()]);
        assert_eq!(state.selected_node_ids(), [a.clone(), b.clone()]);
        let snap = state.snapshot();
        assert_eq!(snap.selected_node_id, a);
        assert_eq!(snap.selected_node_ids, vec![a.clone(), b.clone()]);

        // A plain single-select collapses the set to that node.
        state.select_node(&b);
        assert_eq!(state.selected_node_ids(), [b.clone()]);
        assert_eq!(state.snapshot().selected_node_ids, vec![b.clone()]);

        // Unknown ids are dropped from the set.
        state.select_nodes(&[a.clone(), "missing".to_string()]);
        assert_eq!(state.selected_node_ids(), [a]);

        // Clearing empties the set.
        state.clear_selection();
        assert!(state.selected_node_ids().is_empty());
    }
}
