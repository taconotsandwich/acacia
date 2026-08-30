//! Storage-registration tests, driven against a real `acacia-ecs` World.
//!
//! Each test hand-builds a manifest whose records carry the *real* production
//! thunks (via `__private::make_record`), registers them through the host
//! registry, then `register_script_components` into a live World - so the
//! construct/drop/clone thunks and the extern-"C"->ECS glue bridge are all
//! exercised end to end (insert, read, mutate, despawn, prototype clone).

use alloc::alloc::alloc;
use core::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::abi::{ScriptManifest, ScriptRecord, SCRIPT_ABI_REVISION};

/// A no-callback record for `T` built from the crate's real production thunks.
fn record<T: Default + Clone + Send + Sync + 'static>(name: &'static str) -> ScriptRecord {
    use crate::__private::{deserialize_thunk, make_record, EMPTY_ACCESS, EMPTY_FIELDS};
    make_record::<T>(
        name,
        deserialize_thunk::<T>,
        [None; 11],
        [EMPTY_ACCESS; 5],
        EMPTY_FIELDS,
    )
}

fn manifest(records: &[ScriptRecord]) -> ScriptManifest {
    ScriptManifest {
        abi_revision: SCRIPT_ABI_REVISION,
        record_count: records.len(),
        records: records.as_ptr(),
        data_record_count: 0,
        data_records: core::ptr::null(),
    }
}

/// Register `records` through the host registry.
fn registry_of(records: &[ScriptRecord]) -> NativeScriptRegistry {
    let m = manifest(records);
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: `records` outlives the call; every thunk and name pointer is valid.
    unsafe { registry.register_manifest(&m, None) }.expect("manifest must register");
    registry
}

/// Attach `T`'s default column value onto `entity` through the type-erased
/// construct thunk + `add_component_by_id`, seeding it with `seed`.
///
/// Mirrors the engine's own move-out pattern: an aligned scratch buffer is
/// default-constructed in place, then byte-moved into the column (which becomes
/// the owner). The scratch bytes are then just freed - never dropped as `T` -
/// so a heap-owning field is moved, not double-freed.
fn attach<T>(
    world: &mut World,
    entity: acacia_ecs::Entity,
    entry: &crate::registry::ScriptTypeEntry,
    seed: impl FnOnce(&mut T),
) {
    let cid = entry.component_type_id().expect("column registered");
    let size = entry.size();
    let layout = Layout::from_size_align(size, entry.align()).unwrap();
    let construct = entry.construct();
    // SAFETY: `buf` is `T`-sized and `T`-aligned; the construct thunk initializes
    // it to `T::default()`, we seed it, then hand the bytes to the column. `buf`
    // is freed as raw bytes afterwards, so the moved instance is not dropped here.
    unsafe {
        let buf = alloc(layout);
        assert!(!buf.is_null());
        construct(buf.cast());
        seed(&mut *buf.cast::<T>());
        let bytes = core::slice::from_raw_parts(buf, size);
        world
            .add_component_by_id(entity, cid, bytes)
            .expect("insert must succeed");
        alloc::alloc::dealloc(buf, layout);
    }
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
    assert!(a_info.drop_fn.is_some() && a_info.clone_fn.is_some());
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
    let p = world.get_component_ptr_by_id(e, cid).expect("present");
    // SAFETY: `p` points to a live `Spy` in the column.
    assert_eq!(unsafe { (*p.cast::<Spy>()).hp }, 0);

    // Mutate through the column.
    let m = world.component_ptr_mut_by_id(e, cid).expect("present");
    // SAFETY: `e` is alive and carries the component; we write a valid field.
    unsafe {
        (*m.cast::<Spy>()).hp = 42;
    }
    let p = world.get_component_ptr_by_id(e, cid).unwrap();
    // SAFETY: live column read.
    assert_eq!(unsafe { (*p.cast::<Spy>()).hp }, 42);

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
    let m = world.component_ptr_mut_by_id(proto, cid).unwrap();
    // SAFETY: both entities are alive and carry the component.
    unsafe {
        (*m.cast::<Heapy>()).tag.push_str("-mutated");
    }
    let cp = world.get_component_ptr_by_id(clone, cid).unwrap();
    let pp = world.get_component_ptr_by_id(proto, cid).unwrap();
    // SAFETY: live column reads of two independent Heapy values.
    unsafe {
        assert_eq!(
            (*cp.cast::<Heapy>()).tag,
            "original",
            "clone must be an independent deep copy"
        );
        assert_eq!((*pp.cast::<Heapy>()).tag, "original-mutated");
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
    // align 3 is not a power of two, so `Layout` rejects it. `register_manifest`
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
    assert!(registry
        .get(ScriptTypeId::from_name("test_game::Corrupt"))
        .unwrap()
        .component_type_id()
        .is_none());
}
