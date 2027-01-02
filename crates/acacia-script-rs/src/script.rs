//! The game-facing script API: every item a script crate names.
//!
//! A game names these items as `acacia::script`, through the `acacia` facade
//! it depends on alone. The macros come from `acacia-script-rs-derive`; the
//! traits and types are defined by `acacia-script-host`.

pub use acacia_app::script::Time;
pub use acacia_script_host::behavior::{Behavior, BehaviorInput, BehaviorStep, InstantiateError, Wait};
pub use acacia_script_host::callbacks::{
    Awake, FixedUpdate, LateUpdate, OnApplicationFocusGained, OnApplicationFocusLost, OnApplicationQuit,
    OnApplicationResumed, OnApplicationSuspended, OnDestroy, OnDisable, OnEnable, OnLowMemory, Start, Update,
};
pub use acacia_script_host::ctx::{
    Application, ApplicationError, AssetError, AssetGroupHandle, AssetHandle, AssetLoadError, Assets, DataError, Debug,
    EventStream, Events, OpenUrlError, Options, OptionsType, ProjectSettings, ProjectSettingsType, ReparentMode,
    ResourceSet, SaveMetadata, SaveSystem, ScriptCtx, SpawnError, SpawnOptions, SpawnPlacement, TeleportError, World,
};
pub use acacia_script_host::profiler::{Profiler, ProfilerScope};
pub use acacia_script_host::reference::{NodeId, NodeIdParseError, NodePath, NodePathError};
pub use acacia_script_host::registry::records::InspectorAttribute;
#[cfg(feature = "plugin")]
pub use acacia_script_rs_derive::{
    data, inspector_attribute, options, project_settings, script, script_methods, serializable,
};
