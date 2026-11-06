//! Storage-registration tests, driven against a real `acacia-ecs` World.
//!
//! Each test hand-builds a manifest whose records carry the *real* production
//! thunks (via `__private::make_record`), registers them through the host
//! registry, then `register_script_components` into a live World - so the
//! construct/drop/clone thunks and the extern-"C"->ECS glue bridge are all
//! exercised end to end (insert, read, mutate, despawn, prototype clone).

use acacia_ecs::WorldAccess;
use core::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::registry::records::ScriptRecord;

/// A no-callback record for `T` built from the crate's real production thunks.
fn record<T: Default + Clone + Send + Sync + 'static>(name: &'static str) -> ScriptRecord {
    use crate::__private::{EMPTY_ACCESS, EMPTY_FIELDS, deserialize_thunk, make_record};
    make_record::<T>(
        name,
        deserialize_thunk::<T>,
        [None; 11],
        [EMPTY_ACCESS; 5],
        EMPTY_FIELDS,
    )
}

/// Register `records` through the host registry.
fn registry_of(records: &[ScriptRecord]) -> NativeScriptRegistry {
    let mut registry = NativeScriptRegistry::new();
    registry
        .register_records(records, None)
        .expect("records must register");
    registry
}

fn attach<T: 'static>(
    world: &mut World,
    entity: acacia_ecs::Entity,
    entry: &crate::registry::ScriptTypeEntry,
    seed: impl FnOnce(&mut T),
) {
    let cid = entry.component_type_id().expect("column registered");
    let mut instance = (entry.construct())();
    seed(instance.downcast_mut::<T>().expect("constructor type"));
    world
        .add_boxed_component_by_id(entity, cid, instance)
        .expect("insert must succeed");
}

// ---- Id issuance -----------------------------------------------------------

#[derive(Default, Clone)]
struct Alpha {
    _x: u32,
}

#[derive(Default, Clone)]
struct Beta {
    _a: u64,
    _b: u64,
    _c: u64,
}

#[test]
fn two_types_get_distinct_ids_and_filled_slots() {
    let records = [
        record::<Alpha>("test_game::Alpha"),
        record::<Beta>("test_game::Beta"),
    ];
    let mut registry = registry_of(&records);
    let mut world = World::new();

    let n = register_script_components(&mut world, &mut registry).unwrap();
    assert_eq!(n, 2, "both columns are newly registered");

    let a = registry
        .get(ScriptTypeId::from_name("test_game::Alpha"))
        .unwrap()
        .component_type_id()
        .expect("Alpha slot filled");
    let b = registry
        .get(ScriptTypeId::from_name("test_game::Beta"))
        .unwrap()
        .component_type_id()
        .expect("Beta slot filled");
    assert_ne!(a, b, "distinct script types get distinct component ids");

    // The ids are the real `ComponentTypeId`, and the world registered a column
    // of each script's own layout, with both drop and clone glue.
    let a_info = world
        .component_registry()
        .get(a)
        .expect("Alpha column registered");
    assert_eq!(a_info.layout.size(), core::mem::size_of::<Alpha>());
    assert!(!a_info.byte_accessible && a_info.clone_supported);
    let b_info = world
        .component_registry()
        .get(b)
        .expect("Beta column registered");
    assert_eq!(b_info.layout.size(), core::mem::size_of::<Beta>());
}

#[test]
fn second_pass_is_idempotent() {
    let records = [record::<Alpha>("test_game::Alpha")];
    let mut registry = registry_of(&records);
    let mut world = World::new();

    assert_eq!(
        register_script_components(&mut world, &mut registry).unwrap(),
        1
    );
    let id1 = registry
        .get(ScriptTypeId::from_name("test_game::Alpha"))
        .unwrap()
        .component_type_id();

    // The already-assigned entry is skipped: nothing new, id unchanged.
    assert_eq!(
        register_script_components(&mut world, &mut registry).unwrap(),
        0
    );
    let id2 = registry
        .get(ScriptTypeId::from_name("test_game::Alpha"))
        .unwrap()
        .component_type_id();
    assert_eq!(id1, id2);
}

// ---- Full World lifecycle: insert / read / mutate / despawn ----------------

static SPY_DROPS: AtomicUsize = AtomicUsize::new(0);

#[derive(Default, Clone)]
struct Spy {
    hp: i32,
}

impl Drop for Spy {
    fn drop(&mut self) {
        SPY_DROPS.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn insert_read_mutate_then_despawn_runs_drop_thunk() {
    let records = [record::<Spy>("test_game::Spy")];
    let mut registry = registry_of(&records);
    let mut world = World::new();
    register_script_components(&mut world, &mut registry).unwrap();

    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Spy"))
        .unwrap();
    let cid = entry.component_type_id().unwrap();

    SPY_DROPS.store(0, Ordering::SeqCst);
    let e = world.spawn();
    attach::<Spy>(&mut world, e, entry, |s| s.hp = 0);
    assert_eq!(SPY_DROPS.load(Ordering::SeqCst), 0, "move-in does not drop");

    // Read through the column.
    assert_eq!(
        crate::access::read_component::<Spy>(WorldAccess::from_shared(&world), e, cid)
            .unwrap()
            .hp,
        0
    );

    // Mutate through the column.
    {
        let mut row = WorldAccess::from_shared(&world)
            .component_row_mut_by_id_unasserted(e, cid)
            .unwrap();
        row.typed_mut::<Spy>().unwrap().hp = 42;
    }
    assert_eq!(
        crate::access::read_component::<Spy>(WorldAccess::from_shared(&world), e, cid)
            .unwrap()
            .hp,
        42
    );

    // Despawn -> the column's drop path runs the drop thunk exactly once.
    assert!(world.despawn(e));
    assert_eq!(SPY_DROPS.load(Ordering::SeqCst), 1);
}

// ---- Prototype clone deep-copies heap-owning state -------------------------

static HEAPY_DROPS: AtomicUsize = AtomicUsize::new(0);

#[derive(Default, Clone)]
struct Heapy {
    tag: String,
}

impl Drop for Heapy {
    fn drop(&mut self) {
        HEAPY_DROPS.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn prototype_clone_deep_copies_heap_state() {
    let records = [record::<Heapy>("test_game::Heapy")];
    let mut registry = registry_of(&records);
    let mut world = World::new();
    register_script_components(&mut world, &mut registry).unwrap();

    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Heapy"))
        .unwrap();
    let cid = entry.component_type_id().unwrap();

    HEAPY_DROPS.store(0, Ordering::SeqCst);

    // A prototype carrying a Heapy whose String owns a heap allocation.
    let proto = world.spawn();
    attach::<Heapy>(&mut world, proto, entry, |h| h.tag.push_str("original"));

    // Instantiate the prototype: the engine clones its columns, invoking our
    // clone thunk as the dynamic component's `clone_fn`.
    let clone = world
        .clone_entity_recursive(proto, None)
        .expect("prototype clone");
    assert_ne!(clone, proto);

    // Independent deep copies: mutating the prototype leaves the clone untouched
    // (a shared allocation would surface the mutation on both).
    {
        let mut row = WorldAccess::from_shared(&world)
            .component_row_mut_by_id_unasserted(proto, cid)
            .unwrap();
        row.typed_mut::<Heapy>().unwrap().tag.push_str("-mutated");
    }
    {
        let cp =
            crate::access::read_component::<Heapy>(WorldAccess::from_shared(&world), clone, cid)
                .unwrap();
        let pp =
            crate::access::read_component::<Heapy>(WorldAccess::from_shared(&world), proto, cid)
                .unwrap();
        assert_eq!(cp.tag, "original", "clone must be an independent deep copy");
        assert_eq!(pp.tag, "original-mutated");
    }

    // Despawn both: each Heapy drops exactly once - no double-free of a shared
    // allocation, no leak. Two live instances -> exactly two drops.
    assert!(world.despawn(proto));
    assert!(world.despawn(clone));
    assert_eq!(HEAPY_DROPS.load(Ordering::SeqCst), 2);
}

// ---- Layout validation -----------------------------------------------------

#[test]
fn invalid_layout_is_reported_and_registers_nothing() {
    // align 3 is not a power of two, so `Layout` rejects it. `register_records`
    // copies size/align verbatim without forming a layout, so a corrupt record
    // reaches `register_script_components` and fails there.
    let mut rec = record::<Alpha>("test_game::Corrupt");
    rec.align = 3;
    let records = [rec];
    let mut registry = registry_of(&records);
    let mut world = World::new();

    let err = register_script_components(&mut world, &mut registry).unwrap_err();
    assert!(
        matches!(err, ScriptStorageError::InvalidLayout { align: 3, .. }),
        "{err:?}"
    );
    // All-or-nothing: the slot stays empty and no column was registered.
    assert!(
        registry
            .get(ScriptTypeId::from_name("test_game::Corrupt"))
            .unwrap()
            .component_type_id()
            .is_none()
    );
}
