use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_api_desc::ComponentDescriptor;
use acacia_import::ImporterMetadata;

use super::reference_field_commands::SerializedReferenceFieldValue;
use super::tool::{ToolId, ToolSet};
use super::{
    AnimationPanelView, AssetEntry, ConsoleEntry, EditorDiagnostic, InspectorField,
    InspectorSection, Node, ScriptBehaviorEntry, TimelinePanelView,
};
#[cfg(feature = "editor-package-acacia-graph")]
use crate::graph_authoring::{GraphEditorSnapshot, GraphNodeCreateOption, GraphTemplateOption};
use crate::play::{PlayCursor, PlaySessionState, PlayTextInput};
use crate::recent::RecentProjectEntry;

#[derive(Clone, Debug, PartialEq)]
pub struct EditorPanelSnapshot {
    pub presentation: crate::presentation::EditorPresentation,
    pub log_panel: crate::presentation::activity::LogPanel,
    pub project_name: String,
    pub project_path: String,
    pub nodes: Vec<Node>,
    pub inspector_fields: Vec<InspectorField>,
    pub assets: Vec<AssetEntry>,
    pub camera_renderer_defaults: HashMap<String, String>,
    pub component_descriptors: Vec<ComponentDescriptor>,
    pub script_behaviors: Vec<ScriptBehaviorEntry>,
    pub script_behavior_discovery_error: Option<String>,
    /// Short names of the available data-asset types, in manifest order. Drives the
    /// shell's "New Data Asset" type picker; empty when no schema has been built.
    pub data_asset_types: Vec<String>,
    pub console_entries: Vec<ConsoleEntry>,
    /// The sequence number of `console_entries[0]`; the entry at index `i` is
    /// number `console_first_sequence + i`.
    pub console_first_sequence: u64,
    /// Whether a component descriptor manifest has been loaded. An empty loaded
    /// manifest means "no known component descriptors"; an absent manifest means
    /// component descriptor diagnostics cannot be evaluated yet.
    pub component_manifest_available: bool,
    /// Derived editor validation diagnostics for authored data. These are not
    /// stored in console history; UI/host views merge them at display time.
    pub diagnostics: Vec<EditorDiagnostic>,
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
    pub active_tool: ToolId,
    /// The tools the editor can activate: the built-ins and the declared ones.
    pub tools: ToolSet,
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
    /// Per-expanded-node node_asset baseline component tables, keyed by expanded node
    /// id. Lets consumers compute per-property override status. Empty for nodes
    /// that are not node_asset-instance members.
    pub instance_baselines: HashMap<String, acacia_binary::Table>,
    /// The selected node's inspector rows grouped into collapsible sections.
    pub inspector_sections: Vec<InspectorSection>,
    /// The fold keys of the Inspector's collapsed sections and `Group`
    /// foldouts, which fold the rows built beside `inspector_sections`, a
    /// node asset's structure.
    pub collapsed_sections: HashSet<String>,
    /// Whether the selected node is part of a node instance.
    pub selected_is_node_instance: bool,
    /// The node_asset source path when the selected node is a node_asset-instance member.
    pub selected_node_asset_path: Option<String>,
    /// Background editor jobs (imports, builds, saves) for the Tasks panel. Empty
    /// in `EditorState::snapshot`; the session snapshot overrides it with the
    /// live queue so the Jobs refresh hint can feed the panel from the snapshot.
    pub jobs: Vec<crate::session::EditorJobSnapshot>,
    /// The GUIs the component editors built for the Inspector's sections.
    /// Empty in `EditorState::snapshot`; the session snapshot overrides it.
    pub component_editor_guis: Vec<crate::session::ComponentEditorGui>,
    /// Script reload lifecycle for editor chrome. Empty authoring state snapshots
    /// default this to `Idle`; the session snapshot overrides it with the
    /// session-owned live value.
    pub script_reload_state: crate::session::ScriptReloadState,
    /// Policy for script changes while play mode is active.
    pub script_change_policy: crate::session::ScriptChangePolicy,
    /// The selected timeline asset, parsed for the Timeline panel. `None` unless
    /// the active asset selection is a timeline `.acaciadata`. Populated by the
    /// session snapshot (the state cannot read project source files).
    pub timeline_panel: Option<TimelinePanelView>,
    pub timeline_selection: crate::presentation::timeline::TimelineSelection,
    /// The open scrub preview of a timeline. `None` when nothing is previewed.
    pub timeline_preview: Option<super::TimelinePreviewSnapshot>,
    /// The selected animation clip asset, parsed for the Animation panel. `None`
    /// unless the active asset selection is a `SpriteAnimationClip` or
    /// `AnimationClip3D` `.acaciadata`.
    pub animation_panel: Option<AnimationPanelView>,
    pub animation_selection: crate::presentation::animation::AnimationSelection,
    pub animation_preview: Option<super::AnimationPreviewView>,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    pub retarget_panel: Option<crate::retarget_authoring::RetargetEditorSnapshot>,
    /// The open inverse kinematics panel, while its graph is the one open.
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-graph"
    ))]
    pub ik_panel: Option<crate::ik_authoring::IkPanelView>,
    /// The open preview of an imported 3D clip. `None` when no clip is
    /// selected, and during Play.
    #[cfg(feature = "editor-package-acacia-animation3d")]
    pub clip_preview: Option<crate::clip_preview::ClipPreviewSnapshot>,
    /// What the selected 3D clip's keys answer to. Populated by the session
    /// snapshot.
    pub clip_source: Option<super::ClipSourceView>,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    pub montage_panel: Option<crate::montage_authoring::MontageEditorSnapshot>,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    pub motion_database_panel:
        Option<crate::motion_database_authoring::MotionDatabaseEditorSnapshot>,
    /// The running preview of an animation graph's imported artifact.
    #[cfg(feature = "editor-package-acacia-animation3d")]
    pub pose_preview: Option<crate::pose_preview::PoseGraphPreviewView>,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    pub pose_mask: Option<crate::pose_preview::PoseMaskView>,
    /// Read-only imported skeleton data, including an explicit failure when its
    /// active-target object cannot be read or validated.
    pub skeleton_inspection: Option<super::SkeletonInspectionView>,
    pub inspector_skeleton_inspection: Option<super::SkeletonInspectionView>,
    /// Project-relative path of the open world document, or `None` when none is
    /// open. Doubles as the document id on the wire.
    pub world_document_path: Option<String>,
    /// Display name of the open world document, or `None` when none is open.
    pub world_document_name: Option<String>,
    /// Play-mode lifecycle. Empty authoring snapshots default this to `Stopped`;
    /// the session snapshot overrides it with the live play session's state.
    pub play_session_state: PlaySessionState,
    /// Whether script reload is currently held by a lock. Session-owned.
    pub script_reload_locked: bool,
    /// Whether the console collapses repeated entries. Session-owned.
    pub console_collapse_enabled: bool,
    /// Whether an interrupted package refresh still needs recovery. While this
    /// is set, every route outside the recovery set is refused. Session-owned.
    pub package_refresh_recovery_pending: bool,
    /// Why package refresh recovery is pending; empty when it is not.
    /// Session-owned.
    pub package_refresh_recovery_message: String,
    /// The running world as the Hierarchy lists it while Play runs, as the
    /// editor last heard of it, or `None` while it holds none. Session-owned.
    pub play_nodes: Option<Arc<Vec<Node>>>,
    /// The cursor the running game asks its window for, or `None` while no
    /// game runs. Session-owned.
    pub play_cursor: Option<PlayCursor>,
    /// Whether the running game takes text, and where it composes, or `None`
    /// while no game runs. Session-owned.
    pub play_text_input: Option<PlayTextInput>,
    pub play_input_state: std::sync::Arc<crate::play::PlayInputState>,
    pub play_input_error: Option<String>,
    pub play_input_trace_paused: bool,
    /// The launcher's recent projects, newest first. Session-owned.
    pub recent_projects: Vec<RecentProjectEntry>,
    /// The window size the project's player settings give the built player,
    /// which the Game View offers beside a free size. Session-owned.
    pub player_window_size: (u32, u32),
    /// The open project's importer catalog, in catalog order, or the import
    /// service failure that stands in for it. Session-owned.
    pub asset_importers: Result<Vec<ImporterMetadata>, String>,
    /// The open Graph authoring session, or `None` when no Graph is open.
    /// Session-owned.
    #[cfg(feature = "editor-package-acacia-graph")]
    pub graph_editor: Option<GraphEditorSnapshot>,
    /// The node palette for the open Graph; empty when none is open.
    /// Session-owned.
    #[cfg(feature = "editor-package-acacia-graph")]
    pub graph_node_create_options: Vec<GraphNodeCreateOption>,
    /// The documents a new Graph asset can start as, from the loaded graph
    /// editors. Session-owned.
    #[cfg(feature = "editor-package-acacia-graph")]
    pub graph_templates: Vec<GraphTemplateOption>,
    /// Serialized-reference field values for every attached component that
    /// declares one, keyed by node and component. State-owned: it is built from
    /// the expanded node graph and the field-map metadata the state holds.
    pub component_reference_values: Vec<ComponentReferenceValues>,
}

/// The serialized-reference field values one component contributes on one node.
///
/// `Inspection.Inspector.GetValue` reads a single path out of this; carrying the
/// whole set lets the snapshot answer it without the expanded node graph.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentReferenceValues {
    pub node_id: String,
    pub component: String,
    /// Every reference role path on the component paired with its value, or the
    /// field-map failure that replaces the whole set.
    pub values: Result<Vec<(String, SerializedReferenceFieldValue)>, String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EditorDirtyState {
    pub world: bool,
    pub asset_registry: bool,
    pub project_settings: bool,
    pub scripts: bool,
}

impl EditorDirtyState {
    pub fn any(&self) -> bool {
        self.world || self.asset_registry || self.project_settings || self.scripts
    }
}
