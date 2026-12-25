//! The game-facing script API: every item a script crate names.
//!
//! A game names these items as `acacia::script`, through the `acacia` facade
//! it depends on alone. The macros come from `acacia-script-rs-derive`; the
//! traits and types are defined by `acacia-script-host`.

pub use acacia_app::script::Time;
pub use acacia_script_host::behavior::{Behavior, BehaviorInput, BehaviorStep};
pub use acacia_script_host::callbacks::{
    Awake, FixedUpdate, LateUpdate, OnApplicationFocusGained, OnApplicationFocusLost, OnApplicationQuit,
    OnApplicationResumed, OnApplicationSuspended, OnDestroy, OnDisable, OnEnable, OnLowMemory, Start, Update,
};
pub use acacia_script_host::ctx::{
    Application, AssetGroupHandle, AssetHandle, AssetLoadError, Assets, Debug, EventStream, Events, NodeAsset, Options,
    OptionsType, ReparentMode, ResourceSet, SaveMetadata, SaveSystem, ScriptCtx, SpawnOptions, World,
};
pub use acacia_script_host::profiler::{Profiler, ProfilerScope};
pub use acacia_script_host::reference::{NodeId, NodePath};
pub use acacia_script_host::registry::records::InspectorAttribute;
#[cfg(feature = "plugin")]
pub use acacia_script_rs_derive::{data, inspector_attribute, options, script, script_methods, serializable};

#[cfg(feature = "plugin")]
pub mod editor {
    pub use acacia_script_rs_derive::{
        RouteSchema, asset_postprocessor, asset_preview_provider, build_processor, component_editor,
        custom_field_drawer, draw_gizmo, editor_tool, editor_window, field_drawer, graph_live_adapter,
        graph_node_preview_provider, graph_schema, menu_item, on_code_deinitializing, on_code_initializing,
        on_code_loaded, on_code_unloading, on_entering_edit_mode, on_exiting_edit_mode, on_exiting_play_mode, overlay,
        route, settings_page, shortcut,
    };
}
