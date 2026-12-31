mod classification_fields;
#[cfg(test)]
pub(crate) use acacia_api_desc::FieldType;
#[cfg(test)]
use acacia_api_desc::{ComponentDescriptor, DescriptorValue};
use acacia_api_manifest::DescriptorManifest;
#[cfg(test)]
use acacia_node::COMPONENT_METADATA_TABLE;
#[cfg(test)]
use acacia_node::TransformData2D;
#[cfg(test)]
use acacia_node::component_table_enabled;
use acacia_node::{NODE_FILE_FORMAT, NodeFile};
#[cfg(test)]
use acacia_node::{NodeError, NodeInstanceResolver};
#[cfg(test)]
use acacia_node::{NodeHeader, NodeSettings, TransformData3D};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

const MAX_NODE_NAME_LEN: usize = acacia_node::name::MAX_BYTES;
pub const DISABLED_COMPONENT_KEY: &str = "acacia.core.Disabled";

#[path = "state/asset_model.rs"]
mod asset_model;
#[path = "state/authored_world.rs"]
mod authored_world;
#[path = "state/command_history.rs"]
mod command_history;
pub use command_history::AbortableOperationScope;
#[path = "state/command_snapshots.rs"]
mod command_snapshots;
#[path = "state/command_state.rs"]
mod command_state;
#[path = "state/component_field_commands.rs"]
mod component_field_commands;
#[path = "state/component_inspector_state.rs"]
mod component_inspector_state;
#[path = "state/component_tables.rs"]
mod component_tables;
#[path = "state/console.rs"]
mod console;
#[path = "state/diagnostics.rs"]
mod diagnostics;
#[path = "state/dimensions.rs"]
mod dimensions;
#[path = "state/document_state.rs"]
mod document_state;
#[path = "state/error.rs"]
mod error;
pub use selection::ToolActivationError;
#[path = "state/extensions.rs"]
mod extensions;
#[path = "state/failed_loads.rs"]
mod failed_loads;
#[path = "state/field_display.rs"]
mod field_display;
#[path = "state/field_hints.rs"]
mod field_hints;
#[path = "state/field_kinds.rs"]
mod field_kinds;
#[path = "state/field_path.rs"]
mod field_path;
#[path = "state/field_values.rs"]
mod field_values;
#[path = "state/heap_bytes.rs"]
mod heap_bytes;
#[path = "state/held_world_command.rs"]
mod held_world_command;
#[path = "state/import_diagnostics.rs"]
mod import_diagnostics;
#[path = "state/inspector.rs"]
mod inspector;
#[path = "state/inspector_commands.rs"]
mod inspector_commands;
#[path = "state/inspector_rows.rs"]
mod inspector_rows;
#[path = "state/inspector_state.rs"]
mod inspector_state;
#[path = "state/instance_override_commands.rs"]
mod instance_override_commands;
#[path = "state/multi_inspector.rs"]
mod multi_inspector;
#[path = "state/node_asset_commands.rs"]
mod node_asset_commands;
#[path = "state/node_commands.rs"]
mod node_commands;
#[path = "state/node_delete_commands.rs"]
mod node_delete_commands;
#[path = "state/node_graph_state.rs"]
mod node_graph_state;
#[path = "state/node_hierarchy_commands.rs"]
mod node_hierarchy_commands;
#[path = "state/node_inspector_commands.rs"]
mod node_inspector_commands;
#[path = "state/node_instance_overrides.rs"]
mod node_instance_overrides;
#[path = "state/node_instances.rs"]
mod node_instances;
#[path = "state/node_model.rs"]
mod node_model;
#[path = "state/node_placement.rs"]
mod node_placement;
#[path = "state/node_preset_commands.rs"]
mod node_preset_commands;
#[path = "state/node_snapshot.rs"]
mod node_snapshot;
#[path = "state/node_transform_overrides.rs"]
mod node_transform_overrides;
#[path = "state/node_transforms.rs"]
mod node_transforms;
#[path = "state/node_validation.rs"]
mod node_validation;
#[path = "state/operation_scopes.rs"]
mod operation_scopes;
pub(crate) use operation_scopes::OperationScopeError;
#[path = "state/reference_field_commands.rs"]
mod reference_field_commands;
#[path = "state/refreshed_assets.rs"]
mod refreshed_assets;
#[path = "state/requirements.rs"]
mod requirements;
#[path = "state/revised.rs"]
mod revised;
#[path = "state/script_commands.rs"]
mod script_commands;
#[path = "state/script_field_commands.rs"]
mod script_field_commands;
mod script_field_defaults;
#[path = "state/script_inspector_state.rs"]
mod script_inspector_state;
#[path = "state/script_model.rs"]
mod script_model;
mod script_override_commands;
mod section_enable;
#[path = "state/selection.rs"]
mod selection;
#[path = "state/settings_inspector_state.rs"]
mod settings_inspector_state;
mod skeleton_view;
#[path = "state/snapshot.rs"]
mod snapshot;
#[path = "state/snapshot_handle.rs"]
mod snapshot_handle;
#[cfg(test)]
#[path = "tests/state/test_project_import/mod.rs"]
mod test_project_import;
#[path = "state/tool.rs"]
mod tool;
#[path = "state/value_format.rs"]
mod value_format;
#[path = "state/views.rs"]
mod views;
#[path = "state/world_pose.rs"]
mod world_pose;
pub use asset_model::{AssetEntry, AssetLifecycleState};
pub use authored_world::AuthoredWorld;
use command_state::{CommandHistory, EditorCommand, SelectionState, WorldDocumentMetadata};
#[cfg(test)]
use component_tables::node_components_active;
pub use component_tables::{ComponentValuesLookup, normalize_active_components};
pub use console::{
    ConsoleEntry, ConsoleLevel, EditorDiagnostic, EditorDiagnosticCode, EditorDiagnosticScope,
    EditorDiagnosticSeverity, console_entries_with_diagnostics,
};
pub(crate) use diagnostics::component_descriptor_matches_name;
pub use diagnostics::editor_diagnostics_for_nodes;
pub use dimensions::{
    NodeDimension, component_attaches_to, component_dimension_label, dimension_label, transform_section_title,
};
pub use error::EditorStateError;
pub use extensions::{SnapshotExtension, SnapshotExtensions};
pub(crate) use field_display::format_component_json;
pub(crate) use field_display::raw_number_field;
pub use field_display::{format_component_field, format_component_value};
pub use field_hints::{FieldHints, FieldRange};
pub(crate) use field_hints::{field_label, foldout_key, map_foldouts, ordered, place_in_foldouts};
#[cfg(test)]
pub(crate) use field_kinds::LAYER_COUNT;
pub(crate) use field_kinds::editor_kind_for_field;
pub use field_kinds::{
    asset_type_for_field, editor_kind_for_descriptor_field, flags_attribute_names, format_layer_mask_summary,
    inspector_attribute_keys, resolve_layer_names,
};
pub(crate) use field_kinds::{
    is_unsettable, is_unsettable_enum, is_unsettable_table, reference_picker_display, reference_type_option_values,
    unsettable_display, unsettable_enum_picker, unsettable_table_picker,
};
pub use field_path::ComponentArrayOp;
#[cfg(test)]
use field_path::{array_at_path, set_field_path_value};
pub(crate) use field_path::{default_value_for_type, resolve_leaf_type};
pub(crate) use field_values::{f32_range_error, parse_component_field_value};
pub(crate) use held_world_command::{HeldComponentChange, HeldComponentTarget, HeldWorldCommand};
pub(crate) use inspector::collapsed_foldouts;
pub use inspector::{DropPosition, InspectorField, InspectorSection, SectionKind, is_transform_group};
#[cfg(test)]
use inspector_rows::editor_kind_for_script_value;
pub(crate) use multi_inspector::MIXED_FIELD_VALUE;
pub(crate) use node_hierarchy_commands::ReparentPlacement;
use node_instances::ExpansionMeta;
pub(crate) use node_instances::InstanceBaselines;
pub use node_model::Node;
pub use node_placement::NewNodeParent;
pub(crate) use node_snapshot::NodeSnapshot;
pub use reference_field_commands::{
    SerializedReferenceEditorMetadata, SerializedReferenceFieldValue, SerializedReferenceTypeDefaults,
};
pub use revised::Revised;
pub(crate) use script_model::MANAGED_SCRIPT_KEY_PREFIX;
pub use script_model::ScriptBehaviorEntry;
pub use skeleton_view::{SkeletonBoneView, SkeletonInspectionView, SkeletonPoseView, SkeletonPreviewMode};
pub use snapshot::{ComponentReferenceValues, EditorDirtyState, EditorPanelSnapshot};
pub use snapshot_handle::{PublishedSnapshot, SnapshotHandle};
pub use tool::{BuiltinTool, ToolEntry, ToolIcon, ToolId, ToolSet};
pub use views::{
    AnimationKeyView, AnimationLaneView, AnimationPanelView, AnimationPreviewView, ClipSourceAction, ClipSourceView,
    TimelineClipView, TimelineFieldView, TimelineKeyView, TimelineMarkerView, TimelinePanelView,
    TimelinePreviewSnapshot, TimelineSampleEdit, TimelineSampleValue, TimelineTrackView,
};

#[derive(Clone, Debug, PartialEq)]
pub struct EditorState {
    project_name: String,
    project_path: String,
    world_document: Option<WorldDocumentMetadata>,
    world_document_generation: u64,
    /// Authored world nodes. NodeAsset instances are stored as a single node
    /// carrying `instance` + `overrides`; their descendants live in the node_asset.
    /// This is the list that is saved and snapshotted for undo.
    nodes: Revised<Vec<Arc<Node>>>,
    /// Derived view with node instances expanded (root + descendants merged
    /// with overrides). Rebuilt from `nodes` on every mutation. The
    /// inspector and hierarchy read this; identical to `nodes` when no
    /// instances are present.
    expanded_nodes: Revised<Vec<Arc<Node>>>,
    /// Per-expanded-node override provenance, keyed by expanded node id.
    expansion: Revised<HashMap<String, ExpansionMeta>>,
    /// Cache of resolved node_asset `NodeFile`s, keyed by their `instance` path.
    node_asset_sources: HashMap<String, NodeFile>,
    saved_nodes: Revised<Vec<Arc<Node>>>,
    assets: Revised<Vec<AssetEntry>>,
    saved_assets: Revised<Vec<AssetEntry>>,
    /// The attach list every consumer reads: the two halves below merged and
    /// sorted, recomputed whenever either half is replaced.
    script_behaviors: Vec<ScriptBehaviorEntry>,
    /// C# behaviours, from the Build Scripts output manifest.
    managed_script_behaviors: Vec<ScriptBehaviorEntry>,
    /// Rust behaviours, from the native behaviour manifest. Kept apart from the
    /// managed half so rebuilding one language never drops the other.
    native_script_behaviors: Vec<ScriptBehaviorEntry>,
    script_behavior_discovery_error: Option<String>,
    project_settings_dirty: bool,
    scripts_dirty: bool,
    console_entries: Revised<Vec<ConsoleEntry>>,
    /// The sequence number of `console_entries[0]`. Entries are numbered from 1
    /// in the order they were logged, and a number stays with its entry: trimming
    /// or clearing the console advances this instead of renumbering.
    console_first_sequence: u64,
    /// Editor frame number stamped onto console entries created without a
    /// frame of their own.
    console_frame: u64,
    /// Sequence numbers of console entries pushed while running
    /// `ConsoleEntryReceived` handlers; shown in the Console and skipped by
    /// `console_entries_from`.
    console_suppressed_sequences: BTreeSet<u64>,
    /// Nesting depth while `ConsoleEntryReceived` handlers are running.
    console_event_suppression: usize,
    asset_import_diagnostics: BTreeMap<String, EditorDiagnostic>,
    selected_node_id: String,
    /// The full multi-selection set (the active `selected_node_id` is its
    /// primary). Collapses to the active on any single-selection change.
    selected_node_ids: Vec<String>,
    selected_asset_id: String,
    /// The nodes only the running game holds that a selection named while
    /// Play runs. The selection and the Inspector lock may name them until
    /// Play ends.
    running_node_ids: HashSet<String>,
    inspector_locked_target: Option<SelectionState>,
    /// When set, the Inspector targets the project's settings (schema-driven rows
    /// from [`Self::settings_categories`]) instead of a node or asset. This is a
    /// separate target *mode*: it survives a refresh (it is plain editor state,
    /// not rebuilt from the world/asset set) and is cleared the moment a concrete
    /// node or asset selection is applied, restoring the normal inspector.
    project_settings_target: bool,
    /// Settings schemas injected by the shell at construction, one per registered
    /// settings provider. editor-core renders one inspector section per category
    /// when the project-settings target is active. Empty by default.
    settings_categories: Vec<crate::settings_fields::SettingsCategory>,
    /// The settings pages the loaded plugins declare, in path order.
    settings_pages: Vec<crate::settings_fields::SettingsPage>,
    /// The path of the settings page the user opened; at most one is open.
    settings_page: Option<String>,
    /// The current user's editor directories. User-scope settings are stored
    /// under them, outside the project; `None` leaves user settings unstored.
    user_paths: Option<acacia_paths::AcaciaPaths>,
    inspector_debug: bool,
    asset_browser_folder: String,
    tools: ToolSet,
    active_tool: ToolId,
    viewport_status: String,
    history: CommandHistory,
    component_manifest: Option<DescriptorManifest>,
    reference_type_defaults: HashMap<u64, SerializedReferenceTypeDefaults>,
    reference_owner_layouts: HashMap<u64, acacia_script_fields::field_map::FieldBlobEntry>,
    reference_schema: Option<std::sync::Arc<acacia_script_fields::ReferenceSchema>>,
    /// Short names of the data-asset types harvested by the last script build, in
    /// manifest order. Cached so the snapshot can expose the "New Data Asset" type
    /// list without re-reading `data_manifest.json` on every snapshot; refreshed
    /// alongside the asset registry (project open and after a script build).
    data_asset_type_names: Vec<String>,
    /// Collapsed inspector sections, keyed by section fold key (per
    /// component-type, so the fold state is sticky across node selection). Pure
    /// UI state: never part of the undo history or the saved world.
    collapsed_sections: HashSet<String>,
    failed_loads: failed_loads::FailedLoadQueue,
}

impl Default for EditorState {
    fn default() -> Self {
        #[cfg(test)]
        crate::initialize_editor_registry();
        Self {
            project_name: "No Project".to_string(),
            project_path: String::new(),
            world_document: None,
            world_document_generation: 0,
            nodes: Revised::default(),
            expanded_nodes: Revised::default(),
            expansion: Revised::default(),
            node_asset_sources: HashMap::new(),
            saved_nodes: Revised::default(),
            assets: Revised::default(),
            saved_assets: Revised::default(),
            script_behaviors: Vec::new(),
            managed_script_behaviors: Vec::new(),
            native_script_behaviors: Vec::new(),
            script_behavior_discovery_error: None,
            project_settings_dirty: false,
            scripts_dirty: false,
            console_entries: Revised::default(),
            console_first_sequence: 1,
            console_frame: 0,
            console_suppressed_sequences: BTreeSet::new(),
            console_event_suppression: 0,
            asset_import_diagnostics: BTreeMap::new(),
            selected_node_id: String::new(),
            selected_node_ids: Vec::new(),
            selected_asset_id: String::new(),
            running_node_ids: HashSet::new(),
            inspector_locked_target: None,
            project_settings_target: false,
            settings_categories: Vec::new(),
            settings_pages: Vec::new(),
            settings_page: None,
            user_paths: None,
            inspector_debug: false,
            asset_browser_folder: String::new(),
            tools: ToolSet::default(),
            active_tool: BuiltinTool::Select.into(),
            viewport_status: "No world loaded.".to_string(),
            history: CommandHistory::default(),
            component_manifest: None,
            reference_type_defaults: HashMap::new(),
            reference_owner_layouts: HashMap::new(),
            reference_schema: None,
            data_asset_type_names: Vec::new(),
            collapsed_sections: HashSet::new(),
            failed_loads: failed_loads::FailedLoadQueue::default(),
        }
    }
}

impl EditorState {
    pub fn mark_world_saved(&mut self) {
        self.saved_nodes = self.nodes.clone();
        self.push_console_entry(ConsoleEntry::info("World saved.", "project"));
        self.viewport_status = "World saved.".to_string();
    }
}

#[cfg(test)]
#[path = "tests/state/mod.rs"]
pub(crate) mod tests;
