//! Shared test harness for the runner and teardown integration tests.
//!
//! Builds records carrying the crate's *real* production thunks (construct /
//! drop / clone / deserialize and the autoref-resolved callback slots), registers
//! them through the host registry, and stands up a live world with the script
//! columns and the `PendingScriptFields` column - the same setup the attach
//! tests use, factored out so the runner and teardown suites share it.

use acacia_ecs::{ComponentTypeId, Entity, World};
use acacia_scripting_core::{PendingScriptFields, ScriptTypeId};

use crate::abi::{ScriptManifest, ScriptRecord, SCRIPT_ABI_VERSION};
use crate::registry::NativeScriptRegistry;
use crate::storage::register_script_components;

/// Build a [`ScriptRecord`] for a *concrete* script type, resolving its callback
/// slots with the same autoref-specialization probes the `#[script]` derive
/// emits. A macro, not a generic `fn`: the probe only resolves a callback trait
/// at a concrete type (inside a generic `fn` every slot would fall back to
/// `None`).
macro_rules! record {
    ($ty:ty, $name:expr) => {{
        use crate::__private::*;
        let slots: [crate::abi::OptCallbackThunk; 8] = [
            (&Probe::<$ty>(::core::marker::PhantomData)).awake_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_enable_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).start_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).fixed_update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).late_update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_disable_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_destroy_slot(),
        ];
        make_record::<$ty>(
            $name,
            field_deserialize_thunk::<$ty>,
            slots,
            [EMPTY_ACCESS; 4],
            EMPTY_FIELDS,
            &[],
        )
    }};
}

pub(crate) use record;

/// Register `records` through the host registry (no cross-language seam).
pub(crate) fn registry_of(records: &[ScriptRecord]) -> NativeScriptRegistry {
    let manifest = ScriptManifest {
        abi_version: SCRIPT_ABI_VERSION,
        record_count: records.len(),
        records: records.as_ptr(),
    };
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: `records` outlives the call; every thunk and name pointer is valid.
    unsafe { registry.register_manifest(&manifest, None) }.expect("manifest must register");
    registry
}

/// A live world with `registry`'s script columns and the `PendingScriptFields`
/// column registered.
pub(crate) fn world_with_columns(registry: &mut NativeScriptRegistry) -> World {
    let mut world = World::new();
    register_script_components(&mut world, registry).expect("columns register");
    PendingScriptFields::register(&mut world);
    world
}

/// The host-issued column id for the named script (must be registered).
pub(crate) fn cid_of(registry: &NativeScriptRegistry, name: &str) -> ComponentTypeId {
    registry
        .get(ScriptTypeId::from_name(name))
        .expect("script registered")
        .component_type_id()
        .expect("column registered")
}

/// Convert an authored field blob into the wire format the runtime stages.
///
/// Native (Rust) scripts ship compact TLV, so a readable TOML-text blob is
/// parsed and re-encoded to TLV exactly as the packer and loader do. A blob
/// that is not valid TOML (a deliberately corrupt payload) passes through
/// untouched, so the corrupt-input tests still reach the strict reader. Managed
/// (C#) scripts keep their TOML payload - the native router ignores them.
pub(crate) fn authored_fields_blob(name: &str, blob: &[u8]) -> Vec<u8> {
    // Native script names carry the `::` path separator; managed names do not.
    if !name.contains("::") {
        return blob.to_vec();
    }
    match std::str::from_utf8(blob)
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
    {
        Some(table) => acacia_scripting_core::field_tlv::encode_toml_table(&table),
        None => blob.to_vec(),
    }
}

/// Stage authored script fields on `entity`: each `(name, blob, enabled)` becomes
/// one authored entry in the entity's `PendingScriptFields`.
pub(crate) fn stage(world: &mut World, entity: Entity, scripts: &[(&str, &[u8], bool)]) {
    let mut pending = PendingScriptFields::default();
    for (name, blob, enabled) in scripts {
        let bytes = authored_fields_blob(name, blob);
        pending.insert_authored_with_enabled((*name).to_string(), bytes, *enabled);
    }
    world.add_component(entity, pending);
}

/// Read the attached instance of `T` from `entity`'s script column `cid`.
///
/// # Safety
///
/// `cid` must be `T`'s script column and `entity` must carry it.
pub(crate) unsafe fn script<T>(world: &World, entity: Entity, cid: ComponentTypeId) -> &T {
    let ptr = world
        .get_component_ptr_by_id(entity, cid)
        .expect("attached instance present");
    // SAFETY: `cid`'s column stores `T`; `ptr` addresses a live instance.
    unsafe { &*ptr.cast::<T>() }
}
