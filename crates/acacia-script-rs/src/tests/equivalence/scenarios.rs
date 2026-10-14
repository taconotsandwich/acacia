//! The core equivalence scenarios: for each, the *same* program is run declared
//! and exclusive and the two end-worlds are asserted bit-identical. Together they
//! cover every declared-arm operation the declared surface enables - component
//! read/write (own and cross-entity), resource read, the deferred structural
//! commands (`set_parent` / `destroy` / `destroy_delayed` / `set_enabled`), the
//! `find_node` / `resolve_node` lookups, and the full Start / enabled / mask
//! lifecycle.

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use std::sync::Mutex;

use acacia_ecs::{Entity, IncludeInactive, Name, Parent, World};
use acacia_scripting_core::time::TimeResource;

use super::eq_record;
use super::{
    attach_all, run_both, scripts, snapshot, spawn_scripted, Health, Position, Velocity, E,
    RCHILDREN, RNAME, RPOS, RTIME, RVEL, WHP, WPOS,
};
use crate::callbacks::{FixedUpdate, LateUpdate, Start, Update};
use crate::ctx::ScriptCtx;
use crate::reference::NodeRef;
use crate::registry::NativeScriptRegistry;
use crate::test_support::cid_of;

/// Assert both modes produced bit-identical observable world state.
fn assert_world_equivalent(dw: &World, ew: &World) {
    assert_eq!(
        snapshot(dw),
        snapshot(ew),
        "declared and exclusive runs diverged in observable world state",
    );
}

// ---- 1. Own-node read/write + resource read ---------------------------------

/// Integrates `Velocity * dt` into `Position` (own node) and mirrors it into its
/// own struct state - exercising `get` / `get_mut` / `resource`.
#[derive(Default, Clone, PartialEq, Debug)]
struct Mover {
    integrated: f32,
}
impl Update for Mover {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let v = cx.get::<Velocity>().map(|c| c.v).unwrap_or(0.0);
        let dt = cx
            .resource::<TimeResource>()
            .map(|t| t.delta_time)
            .unwrap_or(0.0);
        self.integrated += v * dt;
        if let Some(p) = cx.get_mut::<Position>() {
            p.x += v * dt;
        }
    }
}

#[test]
fn own_node_read_write_and_resource_are_equivalent() {
    let records = [eq_record!(Mover, "eq::Mover", RVEL, WPOS, RTIME, E)];
    let populate = |world: &mut World, registry: &NativeScriptRegistry| {
        for k in 0..4 {
            let e = spawn_scripted(world, "eq::Mover");
            world.add_component(e, Position { x: 0.0 });
            world.add_component(
                e,
                Velocity {
                    v: (k as f32) + 1.0,
                },
            );
        }
        attach_all(world, registry, 4);
    };

    let (dw, dr, ew, er) = run_both(&records, populate, 3);
    assert_world_equivalent(&dw, &ew);
    // Script-struct state (the integrated distance) must match too.
    let cd = cid_of(&dr, "eq::Mover");
    let ce = cid_of(&er, "eq::Mover");
    // SAFETY: each cid is `Mover`'s own column in its world.
    let ds = { scripts::<Mover>(&dw, cd) };
    let es = { scripts::<Mover>(&ew, ce) };
    assert_eq!(ds, es, "per-instance integrated state diverged");
    assert!(ds.iter().any(|(_, m)| m.integrated > 0.0));
}

// ---- 2. Cross-entity shared write -------------------------------------------

static BUMP_TARGET: Mutex<Option<Entity>> = Mutex::new(None);

/// Every instance bumps the *same* target's `Health` - a cross-entity write
/// (`get_on_mut`). Same-type declared instances run in one node, so there is no
/// lost update; the exclusive run bumps identically.
#[derive(Default, Clone)]
struct Bumper;
impl Update for Bumper {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let target = BUMP_TARGET.lock().unwrap().expect("target set");
        if let Some(h) = cx.get_on_mut::<Health>(target) {
            h.value += 1;
        }
    }
}

#[test]
fn cross_entity_shared_write_is_equivalent() {
    let records = [eq_record!(Bumper, "eq::Bumper", E, WHP, E, E)];
    let populate = |world: &mut World, registry: &NativeScriptRegistry| {
        spawn_scripted(world, "eq::Bumper");
        spawn_scripted(world, "eq::Bumper");
        spawn_scripted(world, "eq::Bumper");
        let target = world.spawn();
        world.add_component(target, Health { value: 0 });
        *BUMP_TARGET.lock().unwrap() = Some(target);
        attach_all(world, registry, 3);
    };

    let (dw, _dr, ew, _er) = run_both(&records, populate, 4);
    assert_world_equivalent(&dw, &ew);
    // 3 bumpers x 4 frames = 12 in both modes.
    let target = BUMP_TARGET.lock().unwrap().take().unwrap();
    assert_eq!(dw.get_component::<Health>(target).unwrap().value, 12);
}

// ---- 3. Deferred structural commands: set_parent + set_enabled ---------------

static REPARENT_VICTIM: Mutex<Option<Entity>> = Mutex::new(None);
static REPARENT_TO: Mutex<Option<Entity>> = Mutex::new(None);
static DISABLE_TARGET: Mutex<Option<Entity>> = Mutex::new(None);

/// Reparents a victim and disables a target on its first tick, both through the
/// deferred command queue - exercising `set_parent` and `set_enabled`.
#[derive(Default, Clone)]
struct Restructurer {
    done: bool,
}
impl Update for Restructurer {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if self.done {
            return;
        }
        self.done = true;
        let victim = REPARENT_VICTIM.lock().unwrap().expect("victim set");
        let parent = REPARENT_TO.lock().unwrap().expect("parent set");
        cx.set_parent(victim, parent);
        let target = DISABLE_TARGET.lock().unwrap().expect("target set");
        cx.set_enabled(target, false);
    }
}

#[test]
fn deferred_set_parent_and_set_enabled_are_equivalent() {
    let records = [eq_record!(Restructurer, "eq::Restructurer", RPOS, E, E, E)];
    let populate = |world: &mut World, registry: &NativeScriptRegistry| {
        let s = spawn_scripted(world, "eq::Restructurer");
        world.add_component(s, Position { x: 0.0 });
        let victim = world.spawn();
        let parent = world.spawn();
        let target = world.spawn();
        *REPARENT_VICTIM.lock().unwrap() = Some(victim);
        *REPARENT_TO.lock().unwrap() = Some(parent);
        *DISABLE_TARGET.lock().unwrap() = Some(target);
        attach_all(world, registry, 1);
    };

    let (dw, _dr, ew, _er) = run_both(&records, populate, 3);
    assert_world_equivalent(&dw, &ew);
    let victim = REPARENT_VICTIM.lock().unwrap().take().unwrap();
    let parent = REPARENT_TO.lock().unwrap().take().unwrap();
    let _ = DISABLE_TARGET.lock().unwrap().take();
    assert_eq!(
        dw.get_component::<Parent>(victim).map(|p| p.0),
        Some(parent)
    );
}

// ---- 4. Deferred destroy ----------------------------------------------------

static DESTROY_VICTIM: Mutex<Option<Entity>> = Mutex::new(None);

/// Destroys a victim on its first tick (deferred `destroy`).
#[derive(Default, Clone)]
struct Destroyer {
    done: bool,
}
impl Update for Destroyer {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if self.done {
            return;
        }
        self.done = true;
        let victim = DESTROY_VICTIM.lock().unwrap().expect("victim set");
        cx.destroy(victim);
    }
}

#[test]
fn deferred_destroy_is_equivalent() {
    let records = [eq_record!(Destroyer, "eq::Destroyer", RPOS, E, E, E)];
    let populate = |world: &mut World, registry: &NativeScriptRegistry| {
        let s = spawn_scripted(world, "eq::Destroyer");
        world.add_component(s, Position { x: 0.0 });
        let victim = world.spawn();
        world.add_component(victim, Health { value: 7 });
        *DESTROY_VICTIM.lock().unwrap() = Some(victim);
        attach_all(world, registry, 1);
    };

    let (dw, _dr, ew, _er) = run_both(&records, populate, 2);
    assert_world_equivalent(&dw, &ew);
    let victim = DESTROY_VICTIM.lock().unwrap().take().unwrap();
    assert!(!dw.is_alive(victim) && !ew.is_alive(victim));
}

// ---- 5. Delayed destroy of a subtree (collected at the flush) ---------------

static DELAY_ROOT: Mutex<Option<Entity>> = Mutex::new(None);

/// Schedules a positive-delay destroy of a subtree on its first tick. Both arms
/// enqueue one `DespawnRecursiveDelayed` for the root, whose apply arm collects
/// the subtree at the flush barrier and gives every node the same timer -
/// identical end-state either way. The record's `read(Children)` is no longer
/// needed by `destroy_delayed`.
#[derive(Default, Clone)]
struct DelayedKiller {
    done: bool,
}
impl Update for DelayedKiller {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if self.done {
            return;
        }
        self.done = true;
        let root = DELAY_ROOT.lock().unwrap().expect("root set");
        cx.destroy_delayed(root, 1.0);
    }
}

#[test]
fn delayed_destroy_of_a_subtree_is_equivalent() {
    let records = [eq_record!(
        DelayedKiller,
        "eq::DelayedKiller",
        RCHILDREN,
        E,
        E,
        E
    )];
    let populate = |world: &mut World, registry: &NativeScriptRegistry| {
        let s = spawn_scripted(world, "eq::DelayedKiller");
        // Subtree: root + two children.
        let root = world.spawn();
        let c1 = world.spawn();
        let c2 = world.spawn();
        world.set_parent(c1, root);
        world.set_parent(c2, root);
        let _ = s;
        *DELAY_ROOT.lock().unwrap() = Some(root);
        attach_all(world, registry, 1);
    };

    // Frame 1 schedules (delay 1.0); tick is 0.5/frame, so the timers fire by
    // frame 3. Four frames leaves the whole subtree gone in both modes.
    let (dw, _dr, ew, _er) = run_both(&records, populate, 4);
    assert_world_equivalent(&dw, &ew);
    let root = DELAY_ROOT.lock().unwrap().take().unwrap();
    assert!(!dw.is_alive(root), "declared: subtree root destroyed");
    assert!(!ew.is_alive(root), "exclusive: subtree root destroyed");
    // The children (indices root+1, root+2) are gone too - collected when the
    // command applies at the flush, in both arms.
    assert_eq!(
        dw.entities(IncludeInactive).count(),
        ew.entities(IncludeInactive).count(),
        "same number of survivors",
    );
}

// ---- 6. find_node (gated read(Name)) ----------------------------------------

/// Finds a beacon by name each frame and bumps its `Position` - exercising the
/// declared `find_node` table scan against the exclusive `all_entities` scan.
#[derive(Default, Clone)]
struct Seeker;
impl Update for Seeker {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if let Some(beacon) = cx.find_node("beacon") {
            if let Some(p) = cx.get_on_mut::<Position>(beacon) {
                p.x += 1.0;
            }
        }
    }
}

#[test]
fn find_node_by_name_is_equivalent() {
    let records = [eq_record!(Seeker, "eq::Seeker", RNAME, WPOS, E, E)];
    let populate = |world: &mut World, registry: &NativeScriptRegistry| {
        let s = spawn_scripted(world, "eq::Seeker");
        let _ = s;
        // Two decoys named differently, then the beacon (so the scan must match
        // by name, not by position), then a second "beacon" with a higher index
        // to prove first-by-index wins.
        let d1 = world.spawn();
        world.add_component(d1, Name("decoy".to_string()));
        let beacon = world.spawn();
        world.add_component(beacon, Name("beacon".to_string()));
        world.add_component(beacon, Position { x: 0.0 });
        let beacon2 = world.spawn();
        world.add_component(beacon2, Name("beacon".to_string()));
        world.add_component(beacon2, Position { x: 100.0 });
        attach_all(world, registry, 1);
    };

    let (dw, _dr, ew, _er) = run_both(&records, populate, 3);
    assert_world_equivalent(&dw, &ew);
    // The first-by-index beacon was bumped 3 times; the higher-index one never.
    let bumped: Vec<u32> = snapshot_positions(&dw);
    assert!(
        bumped.contains(&3) && bumped.contains(&100),
        "only the first-by-index beacon advanced: {bumped:?}",
    );
}

/// The `Position.x` (as whole numbers) of every entity carrying one.
fn snapshot_positions(world: &World) -> Vec<u32> {
    let mut xs: Vec<u32> = world
        .entities(IncludeInactive)
        .filter_map(|e| world.get_component::<Position>(e).map(|p| p.x as u32))
        .collect();
    xs.sort_unstable();
    xs
}

// ---- 7. resolve_node (structural-allocation read, no extra declaration) ------

static RESOLVE_UUID: Mutex<Option<uuid::Uuid>> = Mutex::new(None);

/// Resolves a `NodeRef` (authored UUID) each frame and bumps that node's
/// `Position` - exercising `resolve_node`, which needs no per-component
/// declaration (the id map is frozen under the widened structural read).
#[derive(Default, Clone)]
struct Referencer;
impl Update for Referencer {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let uuid = RESOLVE_UUID.lock().unwrap().expect("uuid set");
        if let Some(target) = cx.resolve_node(NodeRef::from_uuid(uuid)) {
            if let Some(p) = cx.get_on_mut::<Position>(target) {
                p.x += 2.0;
            }
        }
    }
}

#[test]
fn resolve_node_by_authored_id_is_equivalent() {
    let records = [eq_record!(Referencer, "eq::Referencer", E, WPOS, E, E)];
    let populate = |world: &mut World, registry: &NativeScriptRegistry| {
        let s = spawn_scripted(world, "eq::Referencer");
        let _ = s;
        let target = world.spawn();
        world.add_component(target, Position { x: 0.0 });
        // Assign a stable authored id and publish it for the script (both worlds
        // spawn `target` at the same index, but `assign_id` mints a random UUID,
        // so we pin one shared UUID via `assign_specific_id`).
        let uuid = uuid::Uuid::from_u128(0xACAC_1A5E);
        world.assign_specific_id(target, uuid);
        *RESOLVE_UUID.lock().unwrap() = Some(uuid);
        attach_all(world, registry, 1);
    };

    let (dw, _dr, ew, _er) = run_both(&records, populate, 3);
    assert_world_equivalent(&dw, &ew);
    let _ = RESOLVE_UUID.lock().unwrap().take();
    // The resolved node was bumped by 2.0 x 3 frames = 6.0 in both modes.
    assert!(snapshot_positions(&dw).contains(&6));
}

// ---- 8. Full lifecycle: Start-once, enabled gating, mask --------------------

const EV_START: u8 = b'S';
const EV_UPDATE: u8 = b'U';
const EV_FIXED: u8 = b'F';
const EV_LATE: u8 = b'L';

/// A full-lifecycle script recording each callback into its own trace - the
/// declared node and the exclusive runner must produce identical traces.
#[derive(Default, Clone, PartialEq, Debug)]
struct Ticker {
    starts: u32,
    trace: Vec<u8>,
}
impl Start for Ticker {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.starts += 1;
        self.trace.push(EV_START);
    }
}
impl Update for Ticker {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_UPDATE);
    }
}
impl FixedUpdate for Ticker {
    fn fixed_update(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_FIXED);
    }
}
impl LateUpdate for Ticker {
    fn late_update(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_LATE);
    }
}

#[test]
fn full_lifecycle_start_enabled_and_mask_are_equivalent() {
    let records = [eq_record!(Ticker, "eq::Ticker", RPOS, E, E, E)];
    let populate = |world: &mut World, registry: &NativeScriptRegistry| {
        let _active = spawn_scripted(world, "eq::Ticker");
        let gated = spawn_scripted(world, "eq::Ticker");
        attach_all(world, registry, 2);
        // The gated instance is disabled from the start: it must never Start or
        // tick in either mode.
        world.set_active(gated, false);
    };

    let (dw, dr, ew, er) = run_both(&records, populate, 3);
    assert_world_equivalent(&dw, &ew);
    let cd = cid_of(&dr, "eq::Ticker");
    let ce = cid_of(&er, "eq::Ticker");
    // SAFETY: each cid is `Ticker`'s own column in its world.
    let ds = { scripts::<Ticker>(&dw, cd) };
    let es = { scripts::<Ticker>(&ew, ce) };
    assert_eq!(ds, es, "lifecycle traces diverged between the two modes");
    // The active instance started exactly once; the gated one never ran.
    assert!(ds.iter().any(|(_, t)| t.starts == 1 && !t.trace.is_empty()));
    assert!(ds.iter().any(|(_, t)| t.starts == 0 && t.trace.is_empty()));
}
