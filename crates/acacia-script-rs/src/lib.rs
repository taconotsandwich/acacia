#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]

//! Rust scripts as first-class equivalents of C# `AcaciaScript`s: the crate a
//! game links.
//!
//! A Rust script is a plain [`Default`]- and [`Clone`]-able struct. Its authored
//! fields are the script's data; its behaviour is expressed by opting in to
//! lifecycle callbacks, exactly as a C# script implements `IAwake`, `IUpdate`
//! and the other interfaces. This crate holds the game-facing API in [`script`]
//! and the macros that register a script. The runtime that registers, attaches
//! and runs scripts is `acacia-script-host`, which a game never names.
//!
//! ```
//! use acacia_script_rs::script::{ScriptCtx, Update, script};
//!
//! #[script]
//! #[derive(Default, Clone)]
//! struct Spinner {
//!     #[field]
//!     speed: f32,
//! }
//!
//! impl Update for Spinner {
//!     fn update(&mut self, cx: &mut ScriptCtx) {
//!         self.speed += cx.delta_time();
//!     }
//! }
//! ```

pub mod script;

/// The world a game's tests attach its scripts to and drive, outside `script`
/// because no script names it. A game turns the `test-harness` feature on in
/// its `[dev-dependencies]`.
#[cfg(feature = "test-harness")]
pub mod test_harness {
    pub use acacia_script_host::test_harness::ScriptHarness;
}

// What the code the macros generate names. An implementation detail of the
// derive crates: every path they emit goes through this module, which a game
// reaches as `acacia::__private::script`, so it depends on the facade alone.
#[cfg(feature = "plugin")]
#[doc(hidden)]
pub mod __private {
    pub use acacia_api_desc::EditorIcons;
    pub use acacia_script_host::ctx::{OptionsType, PersistenceTypeSchema, ScriptCtx};
    pub use acacia_script_host::editor::{
        EDITOR_CALLBACKS, EDITOR_DECLARATIONS, EDITOR_GIZMO_CALLBACKS, EditorAssetAction, EditorAssetPostprocessor,
        EditorAssetPreviewProvider, EditorBuildProcessor, EditorCallback, EditorCommand, EditorComponentEditor,
        EditorComponentType, EditorDeclaration, EditorDeclarationKind, EditorFieldDrawer, EditorGizmoCallback,
        EditorGizmoDrawer, EditorGraphLiveAdapter, EditorGraphNodePreviewProvider, EditorGraphSchema, EditorHook,
        EditorMenuItem, EditorNodeCreation, EditorOverlayDescriptor, EditorSettingsPage, EditorShortcut,
        EditorToolDescriptor, EditorWindowDescriptor, EditorWindowOpens, GizmoTarget, GizmoType,
    };
    pub use acacia_script_host::export::{
        AccessList, AccessName, Asset, AuthoredFieldError, AuthoredScriptFields, AwakeSlot, AwakeSlotFallback,
        BehaviorSlot, BehaviorSlotFallback, CLAIM_AXIS_EVENT_READ, CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE,
        CallbackStatus, CallbackThunk, CaptureScriptFields, Component, ComponentClone, ConstructThunk,
        DATA_RECORD_BUILDERS, DataRecord, DeserializeFields, DeserializeStatus, DeserializeThunk, EMPTY_ACCESS,
        EMPTY_FIELDS, EditorWindowInstances, EnableableComponent, FieldAttribute, FieldContainer, FieldElement,
        FieldKind, FieldMeta, FieldTable, FieldValue, FixedUpdateSlot, FixedUpdateSlotFallback, InspectorArgument,
        InspectorAttribute, InspectorValue, LateUpdateSlot, LateUpdateSlotFallback, LayoutClaim, MethodSlot,
        MethodSlotFallback, NodeRef, OPTIONS_SCHEMA_BUILDERS, OnApplicationFocusGainedSlot,
        OnApplicationFocusGainedSlotFallback, OnApplicationFocusLostSlot, OnApplicationFocusLostSlotFallback,
        OnApplicationQuitSlot, OnApplicationQuitSlotFallback, OnApplicationResumedSlot,
        OnApplicationResumedSlotFallback, OnApplicationSuspendedSlot, OnApplicationSuspendedSlotFallback,
        OnDestroySlot, OnDestroySlotFallback, OnDisableSlot, OnDisableSlotFallback, OnEnableSlot, OnEnableSlotFallback,
        OnLowMemorySlot, OnLowMemorySlotFallback, OptCallbackThunk, Probe, ReplicationPolicy, Resource, RpcSlot,
        RpcSlotFallback, SCRIPT_RECORD_BUILDERS, ScriptFieldAccess, ScriptFieldValues, ScriptPresentation,
        ScriptRecord, ScriptTypeId, StartSlot, StartSlotFallback, String, Table, UpdateSlot, UpdateSlotFallback, Value,
        Vec, acacia_tree, access_list, access_name, awake_thunk, behavior_thunk, build_options_schema, construct_thunk,
        deserialize_thunk, encode_table, enum_to_authored, field_access, field_deserialize_thunk,
        field_drawer_identity, fixed_update_thunk, guard_entry_point, late_update_thunk, layout_claim,
        leak_field_defaults, linkme, make_data_record, make_record, on_application_focus_gained_thunk,
        on_application_focus_lost_thunk, on_application_quit_thunk, on_application_resumed_thunk,
        on_application_suspended_thunk, on_destroy_thunk, on_disable_thunk, on_enable_thunk, on_low_memory_thunk,
        read_enum_field, read_enum_list, read_table, read_table_into, read_table_list, register_column, start_thunk,
        table_to_authored, update_thunk,
    };
    pub use acacia_script_host::methods::ScriptMethods;
    pub use acacia_script_host::rpc::{
        ScriptNetworkContract, ScriptRpcDirection, ScriptRpcInvocationError, ScriptRpcMethod, ScriptRpcMethods,
    };
}
