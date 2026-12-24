//! Shared test harness for the runner and teardown integration tests.
//!
//! Builds records carrying the crate's *real* production thunks (construct /
//! drop / clone / deserialize and the autoref-resolved callback slots), registers
//! them through the host registry, and stands up a live world with the script
//! columns and the `PendingScriptFields` column - the same setup the attach
//! tests use, factored out so the runner and teardown suites share it. Marks
//! user-facing nodes for the tests of the world-wide node queries.

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;

use acacia_ecs::{ComponentTypeId, Entity, World};
use {acacia_script_fields::PendingScriptFields, acacia_scripting_core::ScriptTypeId};

use crate::registry::NativeScriptRegistry;
use crate::registry::records::ScriptRecord;
use crate::storage::register_script_components;

/// Build a [`ScriptRecord`] for a *concrete* script type, resolving its callback
/// slots with the same autoref-specialization probes the `#[script]` derive
/// emits. A macro, not a generic `fn`: the probe only resolves a callback trait
/// at a concrete type (inside a generic `fn` every slot would fall back to
/// `None`).
macro_rules! record {
    ($ty:ty, $name:expr) => {{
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

pub(crate) use record;

/// Register `records` through the host registry (no cross-language seam).
pub(crate) fn registry_of(records: &[ScriptRecord]) -> NativeScriptRegistry {
    let mut registry = NativeScriptRegistry::new();
    registry.register_records(records, None).expect("records must register");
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

/// Convert readable test fields into the single binary format staged at runtime.
/// Deliberately corrupt input passes through so strict-reader tests still cover
/// malformed payloads.
pub(crate) fn authored_fields_blob(blob: &[u8]) -> Vec<u8> {
    match core::str::from_utf8(blob)
        .ok()
        .and_then(|text| toml::from_str::<acacia_binary::Table>(text).ok())
    {
        Some(table) => acacia_binary::binary_value::encode_table(&table).unwrap(),
        None => blob.to_vec(),
    }
}

/// Stage authored script fields on `entity`: each `(name, blob, enabled)` becomes
/// one authored entry in the entity's `PendingScriptFields`.
pub(crate) fn stage(world: &mut World, entity: Entity, scripts: &[(&str, &[u8], bool)]) {
    let mut pending = PendingScriptFields::default();
    for (name, blob, enabled) in scripts {
        let bytes = authored_fields_blob(blob);
        pending.insert_authored_fields_with_enabled((*name).to_string(), bytes, *enabled);
    }
    world.add_component(entity, pending);
}

/// Read a script instance while retaining its checked column borrow.
pub(crate) fn script<T: 'static>(world: &World, entity: Entity, cid: ComponentTypeId) -> acacia_ecs::Borrow<'_, T> {
    crate::access::read_component::<T>(acacia_ecs::WorldAccess::from_shared(world), entity, cid)
        .expect("attached instance has the registered type")
}

/// Stands in for acacia-node's node marker, which this crate cannot name. It
/// is registered under the same name, which is all the `World` queries look
/// it up by.
#[derive(Clone, Copy, acacia_ecs::Component)]
pub(crate) struct NodeMarker;

/// Register the node marker, as acacia-node does when its runtime starts, and
/// return its component id.
pub(crate) fn register_node_marker(world: &mut World) -> ComponentTypeId {
    world.register_component::<NodeMarker>("NodeMarker")
}

/// Mark `nodes` as user-facing nodes, as acacia-node marks every node it
/// creates, and return the marker's component id.
pub(crate) fn mark_nodes(world: &mut World, nodes: &[Entity]) -> ComponentTypeId {
    let marker_id = register_node_marker(world);
    for &node in nodes {
        world.add_component(node, NodeMarker);
    }
    marker_id
}
