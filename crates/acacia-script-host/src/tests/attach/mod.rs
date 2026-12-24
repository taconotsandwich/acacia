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
use crate::callbacks::{Awake, OnDestroy, OnDisable, OnEnable, Update};
use crate::ctx::ScriptCtx;
use crate::export::{AuthoredFieldError, AuthoredScriptFields, DeserializeFields, FieldValue};
use crate::registry::records::ScriptRecord;
use crate::storage::register_script_components;
use crate::teardown::install_native_script_teardown_observer;
use acacia_ecs::world::ComponentHook;
use acacia_scripting_core::script_commands::{self, CoreCommand, DeferredCommandScope, apply_core_commands};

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
        // `field_deserialize_thunk` / `access_list`.
        use crate::export::*;
        let slots: [crate::registry::records::OptCallbackThunk; 14] = [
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
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_suspended_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_resumed_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_low_memory_slot(),
        ];
        make_record::<$ty>(
            $name,
            field_deserialize_thunk::<$ty>,
            slots,
            [access_list(&[]); 5],
            EMPTY_FIELDS,
        )
    }};
}

/// Register `records` through the host registry (no cross-language seam).
fn registry_of(records: &[ScriptRecord]) -> NativeScriptRegistry {
    let mut registry = NativeScriptRegistry::new();
    registry.register_records(records, None).expect("records must register");
    registry
}

/// A live world with `registry`'s script columns registered (unless
/// `register_columns` is false, to exercise the missing-column path) and the
/// `PendingScriptFields` column registered. Returns the world and the pending
/// column id (for reading back what the router consumed).
fn world_for(registry: &mut NativeScriptRegistry, register_columns: bool) -> (World, ComponentTypeId) {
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
    crate::access::read_component::<PendingScriptFields>(
        acacia_ecs::WorldAccess::from_shared(world),
        entity,
        pending_id,
    )
    .map(|pending| pending.scripts.keys().cloned().collect())
    .unwrap_or_default()
}

/// Read a script instance while retaining its checked column borrow.
fn script<T: 'static>(world: &World, entity: Entity, cid: ComponentTypeId) -> acacia_ecs::Borrow<'_, T> {
    crate::access::read_component::<T>(acacia_ecs::WorldAccess::from_shared(world), entity, cid)
        .expect("attached instance has the registered type")
}

mod command_scopes;
mod lifecycle;
mod requirements;
