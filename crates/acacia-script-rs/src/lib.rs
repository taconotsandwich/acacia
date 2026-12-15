#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

//! Rust scripts as first-class equivalents of C# `AcaciaScript`s.
//!
//! A Rust script is a plain [`Default`]- and [`Clone`]-able struct (the blob
//! column default-constructs each instance and deep-clones it on prototype
//! instantiation). Its authored fields are the script's data; its behaviour is
//! expressed by *opting in* to lifecycle callbacks. This mirrors the C# model
//! one-for-one:
//!
//! - **Opt-in like C# interfaces.** Each lifecycle callback is a single-method
//!   trait ([`Awake`], [`OnEnable`], [`Start`], [`Update`], [`FixedUpdate`],
//!   [`LateUpdate`], [`OnDisable`], [`OnDestroy`], [`OnApplicationQuit`],
//!   [`OnApplicationFocusGained`], [`OnApplicationFocusLost`]), exactly
//!   mirroring the C# `IAwake`, `IOnEnable`, ... `IOnApplicationFocusLost`
//!   interfaces. A script implements only the callbacks it needs; there is no
//!   fat base trait to override.
//! - **Zero callbacks is legal.** A struct that implements none of the
//!   lifecycle traits is a perfectly valid script - a pure authored-data
//!   holder, dispatched for nothing. See [`mask`] for how a type's callback set
//!   maps onto the engine's [`acacia_scripting_core::CallbackMask`] bits.
//! - **Names are derived, never authored.** A script's identity is derived from
//!   its Rust path as `<crate>::<TypeIdent>` (the derive macro captures
//!   `CARGO_CRATE_NAME` and the struct identifier). The name hashes into the
//!   single, cross-language script-identity hash space shared with C# scripts;
//!   see [`identity`].
//!
//! This crate is the runtime-side substrate plus the author-facing macros. It
//! carries the script record shapes and the `extern "C"` thunk shapes
//! ([`abi`]), the host-side type table that consumes them ([`registry`]), the
//! [`storage`] module that registers each script type as a dynamic ECS blob
//! column, and the [`script`] / [`data`] macros game code actually writes
//! (re-exported from `acacia-script-rs-derive`; their runtime support lives in
//! the hidden `__private` module). Runtime boot wiring drives this complete
//! path. Nothing here depends on the managed lifecycle machinery in
//! `acacia-scripting-ffi`; the only engine deps are [`acacia_ecs`] and
//! [`acacia_scripting_core`], both strip-survivors.
//!
//! # Authoring a script
//!
//! ```ignore
//! use acacia_script_rs::{script, ScriptCtx, Update};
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

extern crate alloc;

pub use acacia_api_desc::EditorIcons;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

#[cfg(all(test, not(feature = "std")))]
#[path = "tests/test_prelude/mod.rs"]
mod test_prelude;

pub mod access;
pub mod application;
pub mod attach;
pub mod behavior;
pub mod callbacks;
pub mod ctx;
#[cfg(feature = "std")]
#[doc(hidden)]
pub mod diagnostics;
pub mod field_access;
pub mod identity;
#[cfg(any(feature = "std", feature = "plugin"))]
mod inspector_keys;
pub mod lifecycle;
pub mod mask;
pub mod methods;
pub mod parallel;
pub mod profiler;
pub mod reference;
pub mod registry;
#[cfg(feature = "ui")]
pub mod ui;
#[cfg(feature = "std")]
#[doc(hidden)]
pub use inspector_keys::inspector_attribute_key;
#[cfg(feature = "replication")]
pub mod replication;
pub mod runners;
pub mod schedule;
pub mod storage;
pub mod teardown;

// The two renderers of the canonical JSON manifest an image publishes about its
// own scripts - from this image's linked-in records, or from the host tables a
// loaded plugin's manifest was registered into. The document itself is
// `acacia-script-manifest`, which carries no engine dependency, so a consumer
// that only reads a manifest links none of this crate. `serde_json` is std-only,
// so the renderers are.
#[cfg(feature = "std")]
pub mod manifest_json;

// The editor extensions a plugin declares: plain `'static` data appended to
// a linkme distributed slice the editor host walks at startup. Gated on the
// same `plugin` feature as `__private` because it carries a `#[used]` slice
// too, and exactly one image in a process may compile one.
#[cfg(feature = "plugin")]
pub mod editor;

// The authored-`#[field]` deserialization support the `#[script]` derive emits
// paths into. An implementation detail (surfaced only through `__private`), so
// it carries no stability guarantee. Plugin-only: the host consumes each
// record's deserialize *thunk*, never this module directly.
#[cfg(feature = "plugin")]
mod fields;

// The single panic-isolating callback-dispatch primitive shared by attach, the
// stage runners, and teardown. Crate-internal plumbing, no stability guarantee.
mod invoke;

// `OnEnable` / `OnDisable` at the barrier that lands a script toggle.
// Crate-internal plumbing, no stability guarantee.
mod transitions;

// The two lifetime-free handles the `ScriptCtx` is built out of: a stored
// borrow, and a parked component write guard. Crate-internal plumbing, no
// stability guarantee.

// Shared test harness (record builder + world/registry setup) used by the
// runner and teardown integration tests.
#[cfg(test)]
#[path = "tests/test_support/mod.rs"]
mod test_support;

// The parallel-equivalence proof: the same script program run declared vs
// exclusive, asserted to produce observably identical end-world-state.
#[cfg(test)]
#[path = "tests/equivalence/mod.rs"]
mod equivalence;

// The guard-laundering characterization suite and the provenance suite the
// soundness lane fills.
#[cfg(test)]
#[path = "tests/soundness/mod.rs"]
mod soundness;

// The bare-target std-surface guard: every `thread_local!`, `std::sync` and
// `catch_unwind` in this crate's own source must be prose, test-only, or
// carried by a `#[cfg(feature = "std")]` gate, so the aarch64-unknown-none
// no_std check keeps linking the record slices.
#[cfg(all(test, feature = "std"))]
#[path = "tests/nostd_surface.rs"]
mod nostd_surface;

// The producer machinery, gated behind the default-on `plugin` feature.
// This module carries the `#[used]` linkme distributed slice every `#[script]`
// registers into, so exactly one side of the plugin/host boundary may compile
// it: the plugin keeps default features, while the host runtime links this
// crate `default-features = false`. Otherwise a statically linked plugin and
// the host would both define the slice in the merged executable, and linkme's
// duplicate-slice guard aborts the process on first slice read.
#[cfg(feature = "plugin")]
#[doc(hidden)]
#[path = "export.rs"]
pub mod __private;

pub mod rpc;

// The author-facing macros. `#[script]` marks and registers a Rust script;
// `#[data]` does the same for a data-asset type; `#[inspector_attribute]`
// declares a field attribute; `#[serializable]` gives a type a value-tree
// codec through `acacia_tree`. The others' generated paths go through `__private`.
#[cfg(feature = "plugin")]
pub use acacia_script_rs_derive::{data, inspector_attribute, options, script, script_methods, serializable};

/// Collect every [`PersistenceTypeSchema`] declared via `#[options]` in this image.
#[cfg(feature = "plugin")]
pub fn collect_linked_options_schemas() -> alloc::vec::Vec<PersistenceTypeSchema> {
    let mut schemas: alloc::vec::Vec<_> = __private::OPTIONS_SCHEMA_BUILDERS.iter().map(|build| build()).collect();
    schemas.sort_by(|left, right| left.name.cmp(&right.name));
    schemas
}

// The value-tree codecs `#[serializable]` generates code against.
pub use acacia_tree;

pub use access::{
    AccessAxis, AccessResolveError, EventAccessRegistry, EventAccessor, ResourceAccessRegistry, ResourceAccessor,
    event_name, read_component, read_event_stream, read_resource, resolve_script_access, resource_name, write_resource,
};
pub use application::run_native_application_signal;
pub use attach::{NativeAttachError, NativeAttachFailure, NativeAttachReport, attach_pending_native_scripts};
pub use behavior::{Behavior, BehaviorFault, BehaviorHandle, BehaviorInput, BehaviorStatus, BehaviorStep};
pub use callbacks::{
    Awake, FixedUpdate, LateUpdate, OnApplicationFocusGained, OnApplicationFocusLost, OnApplicationQuit, OnDestroy,
    OnDisable, OnEnable, Start, Update,
};
pub use ctx::{
    AssetError, AssetHandle, AssetSeam, AutoSaveConfig, CommandSeam, ComponentIds, DataError, EventIds, EventStream,
    NodeAsset, Options, OptionsChangedHandle, OptionsType, PersistenceError, PersistenceFieldSchema,
    PersistenceRegistry, PersistenceSeam, PersistenceSeamFunctions, PersistenceTypeSchema, RawAutoSaveConfig,
    RawOptionsChangedHandler, ResourceIds, SaveDocument, SaveMetadata, SaveReadResult, SaveSlotInfo,
    SaveStorageAvailability, SaveStorageStatus, SaveSystem, SaveTask, ScriptCtx, ScriptSeams, SpawnOptions,
    SpawnPlacement, clear_persistence_seam, register_persistence_seam,
};
pub use field_access::{ScriptFieldAccess, ScriptFieldValues};
pub use identity::{CS_PATH_SEPARATOR, RUST_PATH_SEPARATOR, ScriptName, ScriptNameError};
pub use lifecycle::NativeScriptStates;
#[cfg(all(feature = "std", feature = "plugin"))]
pub use manifest_json::render_manifest_from_registry;
#[cfg(feature = "std")]
pub use manifest_json::{
    access_axis_name, document_script_reference_fields, field_kind_name, render_manifest_from_registries,
    render_manifest_from_registries_with_zone_schemas,
};
pub use mask::{Callback, combine};
pub use parallel::{DeclaredScriptNode, install_declared_script_nodes};
pub use profiler::{Profiler, ProfilerScope};
pub use reference::{NodePath, NodePathError, NodeRef};
pub use registry::records::{
    AccessList, AccessName, CLAIM_AXIS_COMPONENT_READ, CLAIM_AXIS_COMPONENT_WRITE, CLAIM_AXIS_COUNT,
    CLAIM_AXIS_EVENT_READ, CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, CallbackStatus, CallbackThunk,
    ConstructThunk, DataRecord, DeserializeStatus, DeserializeThunk, FieldAttribute, FieldMeta, InspectorArgument,
    InspectorAttribute, InspectorValue, LayoutClaim, OptCallbackThunk, ScriptPresentation, ScriptRecord,
};
pub use registry::{
    DataTypeEntry, DeclaredLayoutClaim, ForeignClaim, ForeignClaimTable, ForeignClaims, NativeDataRegistry,
    NativeScriptRegistry, RegistryError, ScriptFieldInfo, ScriptReferenceFieldError, ScriptTypeEntry,
    register_native_records,
};
// The self-serving registration entry point, which reads the record slices the
// `plugin` feature compiles rather than records handed in by a caller.
#[cfg(feature = "plugin")]
pub use registry::register_linked_native;
pub use runners::{NativeStageReport, run_native_fixed_update, run_native_late_update, run_native_update};
pub use schedule::{
    NATIVE_SCRIPT_APPLICATION_SIGNAL_NODE_VALUE, NATIVE_SCRIPT_APPLICATION_SIGNAL_PHASE,
    NATIVE_SCRIPT_FIXED_UPDATE_NODE_VALUE, NATIVE_SCRIPT_FIXED_UPDATE_PHASE, NATIVE_SCRIPT_LATE_UPDATE_NODE_VALUE,
    NATIVE_SCRIPT_LATE_UPDATE_PHASE, NATIVE_SCRIPT_NODE_NAMESPACE, NATIVE_SCRIPT_UPDATE_NODE_VALUE,
    NATIVE_SCRIPT_UPDATE_PHASE, native_script_application_signal_key, native_script_fixed_update_key,
    native_script_late_update_key, native_script_update_key,
};
pub use storage::{ScriptStorageError, register_script_components};
pub use teardown::{
    DetachNativeScriptError, detach_native_script, install_native_script_teardown_observer, run_native_despawn_teardown,
};
pub use transitions::install_native_script_activity_observer;

// Canonical core color, geometry, curve, and pose value types shared with C#.
pub use acacia_core::{
    Aabb2D, Aabb3D, BoundsInt, Color, Color32, Frustum, NodePose2D, NodePose3D, Plane, Rect, RectInt, SkinInfluence,
};
pub use acacia_curve::{Curve, CurveInterpolation, CurveKey, Ease, EaseDirection, StepPosition, ValueCurve};

// Re-exported so downstream scripts refer to the one shared identity type,
// never a second copy.
pub use acacia_scripting_core::ScriptTypeId;

pub use acacia_script_fields::ScriptFieldAccessError;

#[cfg(feature = "std")]
pub use acacia_input_core::Key;

// Re-exported so a script in a plugin can name the engine's frame-time resource
// - `cx.resource::<TimeResource>()` - without taking a second dependency just to
// spell the type. The plugin's own `TypeId` for it is *not* the host's; the name
// seam is what makes the lookup work.
pub use acacia_script_time::time::TimeResource;

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
