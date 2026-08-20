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
//!   [`LateUpdate`], [`OnDisable`], [`OnDestroy`]), exactly mirroring the C#
//!   `IAwake`, `IOnEnable`, ... `IOnDestroy` interfaces. A script implements
//!   only the callbacks it needs; there is no fat base trait to override.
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
//! carries the plugin ABI ([`abi`]) - the single `_acacia_scripts`
//! symbol, its `repr(C)` manifest, and the `extern "C"` thunk shapes - the
//! host-side type table that consumes it ([`registry`]), the [`storage`] module
//! that registers each script type as a dynamic ECS blob column, and the
//! [`script`] / [`export_scripts`] macros game code actually writes (re-exported
//! from `acacia-script-rs-derive`; their runtime support lives in the hidden
//! `__private` module). Runtime boot wiring drives this complete path. Nothing
//! here depends on the managed lifecycle machinery in
//! `acacia-scripting-ffi`; the only engine deps are [`acacia_ecs`] and
//! [`acacia_scripting_core`], both strip-survivors.
//!
//! # Authoring a script
//!
//! ```ignore
//! use acacia_script_rs::{script, export_scripts, ScriptCtx, Update};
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
//!
//! // Once, in the plugin crate root:
//! export_scripts!();
//! ```

pub mod abi;
pub mod access;
pub mod attach;
pub mod callbacks;
pub mod ctx;
pub mod identity;
pub mod lifecycle;
pub mod mask;
pub mod parallel;
pub mod reference;
pub mod registry;
pub mod runners;
pub mod schedule;
pub mod storage;
pub mod teardown;

// The authored-`#[field]` deserialization support the `#[script]` derive emits
// paths into. An implementation detail (surfaced only through `__private`), so
// it carries no stability guarantee. Plugin-only: the host consumes each
// record's deserialize *thunk*, never this module directly.
#[cfg(feature = "plugin")]
mod fields;

// The single panic-isolating callback-dispatch primitive shared by attach, the
// stage runners, and teardown. Crate-internal plumbing, no stability guarantee.
mod invoke;

// Shared test harness (record builder + world/registry setup) used by the
// runner and teardown integration tests.
#[cfg(test)]
mod test_support;

// The parallel-equivalence proof: the same script program run declared vs
// exclusive, asserted to produce observably identical end-world-state.
#[cfg(test)]
mod equivalence;

// The producer machinery, gated behind the default-on `plugin` feature.
// This module carries the `#[used]` linkme distributed slice every `#[script]`
// registers into, so exactly one side of the plugin/host boundary may compile
// it: the plugin keeps default features, while the host runtime links this
// crate `default-features = false`. Otherwise a statically linked plugin and
// the host would both define the slice in the merged executable, and linkme's
// duplicate-slice guard aborts the process on first manifest read.
#[cfg(feature = "plugin")]
#[doc(hidden)]
#[path = "export.rs"]
pub mod __private;

// The author-facing macros. `#[script]` marks a struct as a Rust script and
// auto-registers it; `export_scripts!()` emits the plugin's `_acacia_scripts`
// symbol. Both funnel their generated paths through `__private`.
#[cfg(feature = "plugin")]
pub use acacia_script_rs_derive::{export_scripts, script};

pub use abi::{
    AccessList, AccessName, CallbackThunk, ConstructThunk, DeserializeStatus, DeserializeThunk,
    DropThunk, FieldKind, FieldMeta, LayoutClaim, OptCallbackThunk, ScriptManifest, ScriptRecord,
    ScriptsManifestFn, CLAIM_AXIS_COMPONENT_READ, CLAIM_AXIS_COMPONENT_WRITE, CLAIM_AXIS_COUNT,
    CLAIM_AXIS_EVENT_READ, CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, FIELD_FLAGS_KNOWN,
    FIELD_FLAG_LIST, SCRIPTS_MANIFEST_SYMBOL, SCRIPTS_MANIFEST_SYMBOL_STR, SCRIPT_ABI_REVISION,
};
pub use access::{
    event_name, resolve_script_access, resource_name, AccessAxis, AccessResolveError,
    EventAccessRegistry, EventAccessor, EventReadFn, ResourceAccessRegistry, ResourceAccessor,
    ResourceReadFn, ResourceWriteFn,
};
pub use attach::{
    attach_pending_native_scripts, NativeAttachError, NativeAttachFailure, NativeAttachReport,
};
pub use callbacks::{
    Awake, FixedUpdate, LateUpdate, OnDestroy, OnDisable, OnEnable, Start, Update,
};
pub use ctx::{
    AssetError, AssetHandle, AssetSeam, AssetState, CommandSeam, ComponentIds, EventIds,
    ResourceIds, ScriptCtx, ScriptSeams,
};
pub use identity::{ScriptName, ScriptNameError, CS_PATH_SEPARATOR, RUST_PATH_SEPARATOR};
pub use lifecycle::NativeScriptStates;
pub use mask::{combine, Callback};
pub use parallel::{install_declared_script_nodes, DeclaredScriptNode};
pub use reference::NodeRef;
pub use registry::{
    DeclaredLayoutClaim, ForeignClaim, ForeignClaimTable, ForeignClaims, NativeScriptRegistry,
    RegistryError, ScriptFieldInfo, ScriptTypeEntry,
};
pub use runners::{
    run_native_fixed_update, run_native_late_update, run_native_update, NativeStageReport,
};
pub use schedule::{
    native_script_fixed_update_key, native_script_late_update_key, native_script_update_key,
    NATIVE_SCRIPT_FIXED_UPDATE_NODE_VALUE, NATIVE_SCRIPT_FIXED_UPDATE_PHASE,
    NATIVE_SCRIPT_LATE_UPDATE_NODE_VALUE, NATIVE_SCRIPT_LATE_UPDATE_PHASE,
    NATIVE_SCRIPT_NODE_NAMESPACE, NATIVE_SCRIPT_UPDATE_NODE_VALUE, NATIVE_SCRIPT_UPDATE_PHASE,
};
pub use storage::{register_script_components, ScriptStorageError};
pub use teardown::{install_native_script_teardown_observer, run_native_despawn_teardown};

// Re-exported so downstream scripts refer to the one shared identity type,
// never a second copy.
pub use acacia_scripting_core::ScriptTypeId;

// Re-exported so a script in a plugin can name the engine's frame-time resource
// - `cx.resource::<TimeResource>()` - without taking a second dependency just to
// spell the type. The plugin's own `TypeId` for it is *not* the host's; the name
// seam is what makes the lookup work.
pub use acacia_scripting_core::time::TimeResource;

#[cfg(test)]
mod tests {
    //! Cross-module contract tests: a realistic script that opts into a subset
    //! of callbacks, and a zero-callback authored-data holder.

    use super::*;

    /// A script that opts into a subset of the lifecycle (Start + Update +
    /// OnDestroy). Compiling this at all is the trait-object/impl contract test.
    #[derive(Default)]
    struct Mover {
        speed: f32,
        started: bool,
        ticks: u32,
        destroyed: bool,
    }

    impl Start for Mover {
        fn start(&mut self, _cx: &mut ScriptCtx) {
            self.started = true;
        }
    }

    impl Update for Mover {
        fn update(&mut self, cx: &mut ScriptCtx) {
            self.ticks += 1;
            self.speed += cx.delta_time();
        }
    }

    impl OnDestroy for Mover {
        fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
            self.destroyed = true;
        }
    }

    /// A struct that implements none of the lifecycle traits. It is a legal
    /// script: a pure authored-data holder. This compiling is the assertion.
    #[derive(Default)]
    struct AuthoredOnly {
        _label: u32,
    }

    fn ctx() -> ScriptCtx {
        // These callback-dispatch tests never touch the world, so back the
        // context with leaked storage: the returned `ScriptCtx` holds raw
        // pointers, so its `World`/`ScriptSeams` must outlive it (a few bytes
        // leaked per test call is fine in a test binary).
        let world: &'static mut acacia_ecs::World = Box::leak(Box::new(acacia_ecs::World::new()));
        let seams: &'static ScriptSeams = Box::leak(Box::new(ScriptSeams::default()));
        ScriptCtx::new(acacia_ecs::Entity::new(3, 1), 0.5, 0.02, 12.0, world, seams)
    }

    #[test]
    fn subset_script_receives_only_its_callbacks() {
        let mut m = Mover::default();
        let mut cx = ctx();
        m.start(&mut cx);
        m.update(&mut cx);
        m.update(&mut cx);
        m.on_destroy(&mut cx);
        assert!(m.started);
        assert_eq!(m.ticks, 2);
        assert_eq!(m.speed, 1.0);
        assert!(m.destroyed);
    }

    #[test]
    fn zero_callback_struct_is_a_legal_script() {
        // The only thing that matters is that this constructs via Default and
        // needs no lifecycle trait. If it compiles, the contract holds.
        let holder = AuthoredOnly::default();
        assert_eq!(holder._label, 0);
    }
}
