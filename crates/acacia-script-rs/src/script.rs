//! The game-facing script API: every item a script crate names.
//!
//! A game depends on `acacia-script-rs` only and names these items through
//! this module. The macros come from `acacia-script-rs-derive`; the traits and
//! types are defined by `acacia-script-host`.

pub use acacia_api_desc::EditorIcons;
pub use acacia_script_host::behavior::{Behavior, BehaviorInput, BehaviorStep};
pub use acacia_script_host::callbacks::{
    Awake, FixedUpdate, LateUpdate, OnApplicationFocusGained, OnApplicationFocusLost, OnApplicationQuit, OnDestroy,
    OnDisable, OnEnable, Start, Update,
};
pub use acacia_script_host::ctx::{
    AssetHandle, EventStream, NodeAsset, Options, OptionsType, SaveMetadata, SaveSystem, ScriptCtx, SpawnOptions,
};
pub use acacia_script_host::profiler::{Profiler, ProfilerScope};
pub use acacia_script_host::reference::{NodePath, NodeRef};
pub use acacia_script_host::registry::records::InspectorAttribute;
#[cfg(feature = "ui")]
pub use acacia_script_host::ui::{UIListener, UIPresentation};
#[cfg(feature = "plugin")]
pub use acacia_script_rs_derive::{data, inspector_attribute, options, script, script_methods, serializable};
pub use acacia_script_time::time::TimeResource;

#[cfg(feature = "plugin")]
pub mod editor {
    pub use acacia_script_rs_derive::{
        AgenticSchema, agentic_tool, asset_postprocessor, asset_preview_provider, build_processor, component_editor,
        custom_field_drawer, draw_gizmo, editor_tool, editor_window, field_drawer, graph_schema, menu_item,
        on_code_deinitializing, on_code_initializing, on_code_loaded, on_code_unloading, on_entering_edit_mode,
        on_exiting_edit_mode, on_exiting_play_mode, overlay, settings_page, shortcut,
    };
}
