//! The detach hooks of two packages, run for one attachment and for all of an
//! entity.

use acacia_core::engine::EntityBits;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;

const SCRIPT: ScriptTypeId = ScriptTypeId::from_raw_unchecked(0x11);
const OTHER: ScriptTypeId = ScriptTypeId::from_raw_unchecked(0x22);

type Call = (&'static str, Entity, ScriptTypeId, u64);

thread_local! {
    static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
    static FAILS: Cell<bool> = const { Cell::new(false) };
}

fn called(package: &'static str, world: &World, entity: Entity, script_type: ScriptTypeId, attachment: u64) {
    assert!(is_script_attachment_retiring(world, entity, script_type, attachment));
    CALLS.with_borrow_mut(|calls| calls.push((package, entity, script_type, attachment)));
}

/// A world with the hooks of two packages, and an entity with a script of each
/// of `handles`, which is a placeholder where the handle is 0.
fn hooked_world(handles: &[(ScriptTypeId, u64)]) -> (World, Entity) {
    struct First;
    struct Second;
    register_detach_hook::<First>(|world, entity, script_type, attachment| {
        called("first", world, entity, script_type, attachment);
        assert!(!FAILS.replace(false), "the first hook fails");
    });
    register_detach_hook::<Second>(|world, entity, script_type, attachment| {
        called("second", world, entity, script_type, attachment);
    });
    CALLS.take();
    let mut world = World::new();
    let entity = world.spawn();
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let mut store = ManagedScriptStore::new();
    for &(script_type, handle) in handles {
        let slot = ScriptSlot::new(GCHandle(handle), entity_bits, CallbackMask::ALL);
        store
            .insert(entity, script_type, ManagedScriptEntry::new(slot, Vec::new()), 0)
            .expect("the entity has one script of the type");
    }
    world.insert_resource(store);
    (world, entity)
}

fn attachment(world: &World, entity: Entity, script_type: ScriptTypeId) -> u64 {
    world
        .resource::<ManagedScriptStore>()
        .get(entity, script_type)
        .expect("the script is attached")
        .attachment_identity()
}

#[test]
fn each_hook_runs_once_for_the_live_attachment_it_is_asked_for() {
    let (mut world, entity) = hooked_world(&[(SCRIPT, 7), (OTHER, 0)]);
    let identity = attachment(&world, entity, SCRIPT);

    run_detach_hooks(&mut world, entity, SCRIPT);

    let expected = ["first", "second"].map(|package| (package, entity, SCRIPT, identity));
    assert_eq!(CALLS.take(), expected);
    assert!(!is_script_attachment_retiring(&world, entity, SCRIPT, identity));

    run_detach_hooks(&mut world, entity, OTHER);
    let elsewhere = world.spawn();
    run_detach_hooks(&mut world, elsewhere, SCRIPT);
    run_entity_detach_hooks(&mut world, elsewhere);
    run_entity_detach_hooks(&mut World::new(), entity);
    assert!(CALLS.with_borrow(Vec::is_empty), "none of these is a live attachment");
}

#[test]
fn a_hook_that_panics_stops_neither_the_next_hook_nor_the_next_script() {
    let (mut world, entity) = hooked_world(&[(SCRIPT, 7), (OTHER, 8)]);
    let expected: Vec<Call> = [SCRIPT, OTHER]
        .into_iter()
        .flat_map(|script_type| {
            let identity = attachment(&world, entity, script_type);
            ["first", "second"].map(|package| (package, entity, script_type, identity))
        })
        .collect();
    FAILS.set(true);

    let failed =
        catch_unwind(AssertUnwindSafe(|| run_entity_detach_hooks(&mut world, entity))).expect_err("the panic goes on");

    assert_eq!(failed.downcast_ref::<&str>(), Some(&"the first hook fails"));
    assert_eq!(CALLS.take(), expected);
}
