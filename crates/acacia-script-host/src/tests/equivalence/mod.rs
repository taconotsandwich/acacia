//! Parallel-equivalence proof: the *same* script program produces observably
//! identical end-world-state whether its scripts run **declared** (the
//! access-carrying parallel nodes of [`crate::parallel`]) or **exclusive** (the
//! world-exclusive stage runners of [`crate::runners`]).
//!
//! # How one program runs two ways
//!
//! The declared/exclusive split is decided by a single fact: a script type whose
//! [`resolved_access`](crate::registry::ScriptTypeEntry::resolved_access) is
//! `Some` runs as a declared parallel node, and one whose access is `None` runs
//! through the exclusive stage runners (which filter to exactly the `None` types).
//! So the *identical* [`ScriptRecord`]s - same callback thunks, same logic - run
//! declared when [`resolve_script_access`] is called and exclusive when it is not.
//! The harness ([`run_both`]) builds the world twice from one record set, resolves
//! access on the declared build only, ticks both `frames` times through a
//! faithfully-wired schedule (the three exclusive stage runners always installed,
//! the declared nodes installed on the declared build), and hands both worlds back
//! for a bit-exact comparison.
//!
//! # What "equivalent" means here
//!
//! [`snapshot`] captures the whole observable world - the live entity set (index +
//! generation), the parent edge of every entity, and the exact bytes of every
//! tracked engine component (`Position`/`Velocity`/`Health`/`Name`) - and
//! [`scripts`] captures each script instance's internal struct state. Two runs are
//! equivalent iff both match exactly. Floats are compared by [`f32::to_bits`], so
//! "equivalent" is bitwise, never approximate.

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use alloc::sync::Arc;

use acacia_app::Time;
use acacia_app::engine::TimeState;
use acacia_ecs::{
    Children, Component, ComponentTypeId, Disabled, Entity, FixedTimestep, Name, Parent, Schedule, World,
};

use crate::access::{ResourceAccessRegistry, resolve_script_access};
use crate::attach::attach_pending_native_scripts;
use crate::export::{EMPTY_ACCESS, access_list, access_name};
use crate::parallel::install_declared_script_nodes;
use crate::registry::NativeScriptRegistry;
use crate::registry::records::{AccessList, AccessName, ScriptRecord};
use crate::runners::{run_native_fixed_update, run_native_late_update, run_native_update};
use crate::schedule::{
    NATIVE_SCRIPT_FIXED_UPDATE_PHASE, NATIVE_SCRIPT_LATE_UPDATE_PHASE, NATIVE_SCRIPT_UPDATE_PHASE,
    native_script_fixed_update_key, native_script_late_update_key, native_script_update_key,
};
use crate::test_support::{registry_of, world_with_columns};

mod scenarios;
#[cfg(feature = "std")]
mod stress;

// ---- Standard engine components the scenarios read and write ----------------

/// A one-`f32` position, integrated by the mover-style scripts.
#[derive(Default, Clone, PartialEq, Debug)]
pub(super) struct Position {
    pub x: f32,
}
impl Component for Position {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

    fn name() -> &'static str {
        "Position"
    }
}

/// A one-`f32` velocity, read by the mover-style scripts.
#[derive(Default, Clone, PartialEq, Debug)]
pub(super) struct Velocity {
    pub v: f32,
}
impl Component for Velocity {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

    fn name() -> &'static str {
        "Velocity"
    }
}

/// A shared, cross-entity write target (a racy read-modify-write in parallel).
#[derive(Default, Clone, PartialEq, Debug)]
pub(super) struct Health {
    pub value: i32,
}
impl Component for Health {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

    fn name() -> &'static str {
        "Health"
    }
}

// ---- Declared access-list building blocks -----------------------------------
//
// A name or two per axis is enough for every scenario (a script that reads
// Velocity and writes Position uses `RVEL` in the read axis and `WPOS` in the
// write axis; a world-wide name search reads the node marker and `Name`).
// The list content is just names; the record axis it is placed in gives it its
// read-vs-write meaning, so `RPOS` and `WPOS` share the one `[Position]` list.

static N_POS: [AccessName; 1] = [access_name("Position")];
static N_VEL: [AccessName; 1] = [access_name("Velocity")];
static N_HP: [AccessName; 1] = [access_name("Health")];
static N_NODE_NAME: [AccessName; 2] = [access_name("NodeMarker"), access_name("Name")];
static N_CHILDREN: [AccessName; 1] = [access_name("Children")];
static N_TIME: [AccessName; 1] = [access_name("Time")];

pub(super) static RPOS: AccessList = access_list(&N_POS);
pub(super) static WPOS: AccessList = access_list(&N_POS);
pub(super) static RVEL: AccessList = access_list(&N_VEL);
pub(super) static WHP: AccessList = access_list(&N_HP);
pub(super) static RNODENAME: AccessList = access_list(&N_NODE_NAME);
pub(super) static RCHILDREN: AccessList = access_list(&N_CHILDREN);
pub(super) static RTIME: AccessList = access_list(&N_TIME);
/// The empty axis (`E`): a script that declares nothing on this axis.
pub(super) const E: AccessList = EMPTY_ACCESS;

/// Build a [`ScriptRecord`] carrying the crate's real autoref-resolved callback
/// slots *and* the four declared-access axis lists. Identical in shape to the
/// runner suite's `record_decl!`; the declared build resolves these lists into an
/// `Access`, the exclusive build leaves them unresolved (so the type stays
/// exclusive).
macro_rules! eq_record {
    ($ty:ty, $name:expr, $cr:expr, $cw:expr, $rr:expr, $rw:expr) => {{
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
            deserialize_thunk::<$ty>,
            slots,
            [$cr, $cw, $rr, $rw, EMPTY_ACCESS],
            EMPTY_FIELDS,
        )
    }};
}
pub(crate) use eq_record;

// ---- The two-mode harness ---------------------------------------------------

/// Register the standard engine components and the frame-timing resources every
/// scenario relies on. `Time` drives the mover integration and is the one
/// resource the runner widens a declared node to read; `FixedTimestep` drives both
/// the `FixedUpdate` accumulator and (via `delta_secs`) the per-frame
/// delayed-destroy tick, so a scheduled destroy actually counts down.
fn prepare_world(registry: &mut NativeScriptRegistry) -> World {
    let mut world = world_with_columns(registry);
    world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");
    world.register_component::<Health>("Health");
    world.register_component::<Name>("Name");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    crate::test_support::register_node_marker(&mut world);
    let mut time = Time::new();
    let time_state = TimeState::of_mut(&mut time);
    time_state.set_delta_secs(0.5);
    time_state.set_fixed_delta_secs(0.5);
    world.insert_resource(time);
    world.insert_resource(FixedTimestep {
        fixed_delta_secs: 0.5,
        delta_secs: 0.5,
        ..FixedTimestep::new()
    });
    world
}

/// Install the three world-exclusive stage runners, exactly as production wiring
/// does. Each skips declared types (filtering `resolved_access().is_none()`), so
/// on the declared build these drive nothing while the declared nodes run, and on
/// the exclusive build they drive everything.
fn install_exclusive_runners(schedule: &mut Schedule, registry: Arc<NativeScriptRegistry>) {
    let r = registry.clone();
    schedule.upsert_exclusive_system(
        NATIVE_SCRIPT_UPDATE_PHASE,
        native_script_update_key(),
        "eq_native_update",
        move |world| {
            run_native_update(world, &r);
        },
    );
    let r = registry.clone();
    schedule.upsert_exclusive_system(
        NATIVE_SCRIPT_FIXED_UPDATE_PHASE,
        native_script_fixed_update_key(),
        "eq_native_fixed",
        move |world| {
            run_native_fixed_update(world, &r);
        },
    );
    schedule.upsert_exclusive_system(
        NATIVE_SCRIPT_LATE_UPDATE_PHASE,
        native_script_late_update_key(),
        "eq_native_late",
        move |world| {
            run_native_late_update(world, &registry);
        },
    );
}

/// Run `records` in one mode: `declared` resolves the access lists (so the types
/// run as parallel nodes), while `!declared` leaves them unresolved (so the types
/// stay exclusive). `populate` spawns entities, adds components, and attaches -
/// identically for both modes. Returns the ticked world plus its registry handle
/// (the latter for reading script state by column id).
fn run_mode(
    records: &[ScriptRecord],
    declared: bool,
    populate: &dyn Fn(&mut World, &NativeScriptRegistry),
    frames: usize,
) -> (World, Arc<NativeScriptRegistry>) {
    let mut registry = registry_of(records);
    let mut world = prepare_world(&mut registry);
    // The resource allowlist is installed for *both* modes, exactly as boot
    // wiring does it: it is the identity seam scripts read resources through, not
    // a declared-access detail.
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<Time>();
    registry.set_resource_access(resources);
    if declared {
        resolve_script_access(&world, &mut registry).expect("declared access resolves");
    }
    populate(&mut world, &registry);

    let mut schedule = Schedule::new();
    if declared {
        install_declared_script_nodes(&mut schedule, &registry);
    }
    let handle = Arc::new(registry);
    install_exclusive_runners(&mut schedule, handle.clone());

    for _ in 0..frames {
        schedule.run_once(&mut world);
    }
    (world, handle)
}

/// Run `records` both ways and return `(declared_world, declared_registry,
/// exclusive_world, exclusive_registry)`.
fn run_both(
    records: &[ScriptRecord],
    populate: impl Fn(&mut World, &NativeScriptRegistry),
    frames: usize,
) -> (World, Arc<NativeScriptRegistry>, World, Arc<NativeScriptRegistry>) {
    let (dw, dr) = run_mode(records, true, &populate, frames);
    let (ew, er) = run_mode(records, false, &populate, frames);
    (dw, dr, ew, er)
}

/// Stage one authored script on a fresh entity (attached later by `attach_all`).
pub(super) fn spawn_scripted(world: &mut World, name: &str) -> Entity {
    let e = world.spawn();
    crate::test_support::stage(world, e, &[(name, b"", true)]);
    e
}

/// Attach every staged script, asserting `expected` instances attached (parity
/// with the runner suite's helper).
fn attach_all(world: &mut World, registry: &NativeScriptRegistry, expected: usize) {
    assert_eq!(attach_pending_native_scripts(world, registry).attached, expected,);
}

// ---- Observable-state capture -----------------------------------------------

/// A bit-exact capture of the whole observable world: the live entity set, the
/// parent edge of every entity, and the exact bytes of every tracked engine
/// component. Two worlds are equivalent iff their snapshots are `==`.
#[derive(PartialEq, Debug, Clone)]
pub(super) struct Snapshot {
    /// `(index, generation)` of every live entity, ascending.
    alive: Vec<(u32, u32)>,
    /// `(index, parent index)` for every live entity carrying a `Parent`.
    parents: Vec<(u32, u32)>,
    /// `(index, position.x bits)` for every live entity carrying a `Position`.
    positions: Vec<(u32, u32)>,
    /// `(index, velocity.v bits)` for every live entity carrying a `Velocity`.
    velocities: Vec<(u32, u32)>,
    /// `(index, health.value)` for every live entity carrying a `Health`.
    healths: Vec<(u32, i32)>,
    /// `(index, name)` for every live entity carrying a `Name`.
    names: Vec<(u32, String)>,
    /// Indices of every live entity carrying the `Disabled` marker (so a deferred
    /// `set_enabled(false)` is observable).
    disabled: Vec<u32>,
}

/// Capture the observable state of `world` (see [`Snapshot`]).
pub(super) fn snapshot(world: &World) -> Snapshot {
    let mut entities: Vec<Entity> = world.entities().collect();
    entities.sort_by_key(|e| e.index());

    let mut snap = Snapshot {
        alive: Vec::new(),
        parents: Vec::new(),
        positions: Vec::new(),
        velocities: Vec::new(),
        healths: Vec::new(),
        names: Vec::new(),
        disabled: Vec::new(),
    };
    for e in entities {
        let i = e.index();
        snap.alive.push((i, e.generation()));
        if world.get_component::<Disabled>(e).is_some() {
            snap.disabled.push(i);
        }
        if let Some(p) = world.get_component::<Parent>(e) {
            snap.parents.push((i, p.0.index()));
        }
        if let Some(p) = world.get_component::<Position>(e) {
            snap.positions.push((i, p.x.to_bits()));
        }
        if let Some(v) = world.get_component::<Velocity>(e) {
            snap.velocities.push((i, v.v.to_bits()));
        }
        if let Some(h) = world.get_component::<Health>(e) {
            snap.healths.push((i, h.value));
        }
        if let Some(n) = world.get_component::<Name>(e) {
            snap.names.push((i, n.0.clone()));
        }
    }
    snap
}

/// Every live instance of script column `cid` as `(entity index, cloned state)`,
/// ascending by index - for comparing script-struct state across the two modes.
pub(super) fn scripts<T: Clone + 'static>(world: &World, cid: ComponentTypeId) -> Vec<(u32, T)> {
    let mut entities: Vec<Entity> = world.entities().collect();
    entities.sort_by_key(|e| e.index());
    let mut out = Vec::new();
    for e in entities {
        if let Some(value) = crate::access::read_component::<T>(acacia_ecs::WorldAccess::from_shared(world), e, cid) {
            out.push((e.index(), value.clone()));
        }
    }
    out
}
