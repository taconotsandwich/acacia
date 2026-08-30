//! End-to-end tests for the native attach router, driven against a real
//! `acacia-ecs` `World`.
//!
//! Each test hand-builds a manifest whose records carry the crate's *real*
//! production thunks (construct / drop / clone, the derive's
//! `field_deserialize_thunk`, and callback slots resolved by the same autoref
//! probes the `#[script]` derive uses), registers them through the host
//! registry, registers the script columns and the `PendingScriptFields` column
//! into a live world, stages authored fields on entities, and then runs
//! [`attach_pending_native_scripts`] - so the whole path (scan -> construct ->
//! deserialize -> insert -> consume -> callbacks) is exercised for real.

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use alloc::sync::Arc;
use alloc::vec;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;
use std::sync::Mutex;

use super::*;
use crate::__private::{AuthoredFieldError, AuthoredScriptFields, DeserializeFields, FieldValue};
use crate::abi::{ScriptManifest, ScriptRecord, SCRIPT_ABI_REVISION};
use crate::callbacks::{Awake, OnDestroy, OnDisable, OnEnable, Update};
use crate::ctx::ScriptCtx;
use crate::storage::register_script_components;
use crate::teardown::install_native_script_teardown_observer;
use acacia_ecs::world::ComponentHook;
use acacia_scripting_core::script_commands::{
    self, apply_core_commands, CoreCommand, DeferredCommandScope,
};

// ---- Harness ---------------------------------------------------------------

/// Build a [`ScriptRecord`] for a *concrete* script type, carrying the real
/// derive-side deserialize thunk plus the callback slots resolved by the same
/// autoref-specialization probes the `#[script]` derive emits.
///
/// This is deliberately a macro, not a generic `fn record<T>()`: the probe only
/// resolves a callback trait at a *concrete* type. Inside a generic function the
/// bound `T: Awake` is unknown, so every probe would fall back to `None` and no
/// callback would ever fire - exactly the trap the derive sidesteps by emitting
/// the probes at the monomorphized type.
macro_rules! record {
    ($ty:ty, $name:expr) => {{
        // The glob brings both the gated `…Slot` impls (on `Probe<T>`) and the
        // unconditional `…SlotFallback` impls (on `&Probe<T>`) into scope so
        // method resolution can pick between them, plus `make_record` /
        // `field_deserialize_thunk` / `EMPTY_ACCESS`.
        use crate::__private::*;
        let slots: [crate::abi::OptCallbackThunk; 11] = [
            (&Probe::<$ty>(::core::marker::PhantomData)).awake_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_enable_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).start_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).fixed_update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).late_update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_disable_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_destroy_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_quit_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_focus_gained_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_focus_lost_slot(),
        ];
        make_record::<$ty>(
            $name,
            field_deserialize_thunk::<$ty>,
            slots,
            [EMPTY_ACCESS; 5],
            EMPTY_FIELDS,
        )
    }};
}

/// Register `records` through the host registry (no cross-language seam).
fn registry_of(records: &[ScriptRecord]) -> NativeScriptRegistry {
    let manifest = ScriptManifest {
        abi_revision: SCRIPT_ABI_REVISION,
        record_count: records.len(),
        records: records.as_ptr(),
        data_record_count: 0,
        data_records: core::ptr::null(),
    };
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: `records` outlives the call; every thunk and name pointer is valid.
    unsafe { registry.register_manifest(&manifest, None) }.expect("manifest must register");
    registry
}

/// A live world with `registry`'s script columns registered (unless
/// `register_columns` is false, to exercise the missing-column path) and the
/// `PendingScriptFields` column registered. Returns the world and the pending
/// column id (for reading back what the router consumed).
fn world_for(
    registry: &mut NativeScriptRegistry,
    register_columns: bool,
) -> (World, ComponentTypeId) {
    let mut world = World::new();
    if register_columns {
        register_script_components(&mut world, registry).expect("columns register");
    }
    let pending_id = PendingScriptFields::register(&mut world);
    (world, pending_id)
}

/// Stage authored script fields on `entity`: each `(name, blob, enabled)` becomes
/// one authored entry in the entity's `PendingScriptFields`.
fn stage(world: &mut World, entity: Entity, scripts: &[(&str, &[u8], bool)]) {
    let mut pending = PendingScriptFields::default();
    for (name, blob, enabled) in scripts {
        let bytes = crate::test_support::authored_fields_blob(blob);
        pending.insert_authored_fields_with_enabled((*name).to_string(), bytes, *enabled);
    }
    world.add_component(entity, pending);
}

/// The names still pending on `entity` after a pass (empty if the component or
/// entity is gone). Order-independent membership is what the tests assert on.
fn pending_names(world: &World, entity: Entity, pending_id: ComponentTypeId) -> Vec<String> {
    let Some(ptr) = world.get_component_ptr_by_id(entity, pending_id) else {
        return Vec::new();
    };
    // SAFETY: `pending_id`'s column stores `PendingScriptFields`; `ptr` is live.
    let pending = unsafe { &*ptr.cast::<PendingScriptFields>() };
    pending.scripts.keys().cloned().collect()
}

/// Read the attached instance of `T` from `entity`'s script column `cid`.
///
/// # Safety
///
/// `cid` must be `T`'s script column and `entity` must carry it.
unsafe fn script<T>(world: &World, entity: Entity, cid: ComponentTypeId) -> &T {
    let ptr = world
        .get_component_ptr_by_id(entity, cid)
        .expect("attached instance present");
    // SAFETY: `cid`'s column stores `T`; `ptr` addresses a live instance.
    unsafe { &*ptr.cast::<T>() }
}

mod command_scopes;
mod lifecycle;
