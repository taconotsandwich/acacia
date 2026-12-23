//! End-to-end tests for the declared-access parallel runner, driven through a
//! real `acacia-ecs` [`Schedule`] over a real `World` - the exact dispatch path
//! production uses (`run_once` -> phase executor -> rayon workers).
//!
//! Concurrency claims are *proved*, not classified, where the test says so: the
//! overlap test uses a two-party rendezvous barrier inside the callbacks (both
//! scripts observe each other mid-callback, impossible under serialization),
//! with explicit expectations in isolated sequential and parallel Cargo builds.
//! A dedicated one-worker pool also checks the sequential fallback. Serialization
//! of conflicting types is proved behaviourally (an overlap-detecting critical
//! section plus a lost-update check) *and* via `Access::conflicts_with`, the
//! predicate the executor's dependency graph is built from.

use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use core::time::Duration;
use std::sync::Mutex;
use std::time::Instant;

use acacia_app::Time;
use acacia_app::engine::TimeState;
use acacia_ecs::{Component, Entity, Parent, Schedule, World};
use acacia_script_time::schedule_sets::NATIVE_SCRIPTS_UPDATE_SET;
use acacia_scripting_core::ScriptTypeId;

use super::install_declared_script_nodes;
use crate::access::{ResourceAccessRegistry, resolve_script_access};
use crate::attach::attach_pending_native_scripts;
use crate::callbacks::{FixedUpdate, LateUpdate, OnDisable, OnEnable, Start, Update};
use crate::ctx::{ReparentMode, ScriptCtx};
use crate::export::{EMPTY_ACCESS, access_list, access_name};
use crate::registry::NativeScriptRegistry;
use crate::registry::records::{AccessList, AccessName, ScriptRecord};
use crate::runners::run_native_update;
use crate::schedule::{NATIVE_SCRIPT_UPDATE_PHASE, native_script_update_key};
use crate::test_support::{cid_of, registry_of, script, stage, world_with_columns};

// ---- Harness ----------------------------------------------------------------

/// Build a [`ScriptRecord`] with real autoref-resolved callback slots *and*
/// declared-access lists (the `record!` harness macro hard-codes empty access).
/// The four axis arguments are [`AccessList`] values (see the statics below).
macro_rules! record_decl {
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

// Engine-like components the scripts declare access to, registered by name.
struct Position {
    x: f32,
}
impl Component for Position {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::never();

    fn name() -> &'static str {
        "Position"
    }
}
struct Velocity {
    v: f32,
}
impl Component for Velocity {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::never();

    fn name() -> &'static str {
        "Velocity"
    }
}
struct Health {
    value: i32,
}
impl Component for Health {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::never();

    fn name() -> &'static str {
        "Health"
    }
}

// Declared-access name lists and their `AccessList` views ('static, as the
// derive would emit them). `RP` = read Position (the "make it declared, conflict
// with nothing" declaration most fixtures use), `E` = empty axis.
static READ_POS: [AccessName; 1] = [access_name("Position")];
static READ_VEL: [AccessName; 1] = [access_name("Velocity")];
static WRITE_POS: [AccessName; 1] = [access_name("Position")];
static WRITE_HP: [AccessName; 1] = [access_name("Health")];
static READ_TIME: [AccessName; 1] = [access_name("Time")];
static RP: AccessList = access_list(&READ_POS);
static RV: AccessList = access_list(&READ_VEL);
static WP: AccessList = access_list(&WRITE_POS);
static WH: AccessList = access_list(&WRITE_HP);
static RT: AccessList = access_list(&READ_TIME);
const E: AccessList = EMPTY_ACCESS;

/// Registry + world with the named engine components, `Time`
/// (delta 0.5s), and every declared access resolved - ready to install nodes.
fn setup(records: &[ScriptRecord]) -> (NativeScriptRegistry, World) {
    let mut registry = registry_of(records);
    let mut world = world_with_columns(&mut registry);
    world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");
    world.register_component::<Health>("Health");
    // Hierarchy columns, so a flushed SetParent command can wire an edge.
    world.register_component::<Parent>("Parent");
    world.register_component::<acacia_ecs::Children>("Children");
    let mut time = Time::new();
    TimeState::of_mut(&mut time).set_delta_secs(0.5);
    world.insert_resource(time);
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<Time>();
    registry.set_resource_access(resources);
    resolve_script_access(&world, &mut registry).expect("declared access resolves");
    (registry, world)
}

/// Spawn an entity staged with one authored script (attach it via
/// [`attach_pending_native_scripts`] afterwards).
fn spawn_scripted(world: &mut World, name: &str) -> Entity {
    let entity = world.spawn();
    stage(world, entity, &[(name, b"", true)]);
    entity
}

fn attach_all(world: &mut World, registry: &NativeScriptRegistry, expected: usize) {
    assert_eq!(attach_pending_native_scripts(world, registry).attached, expected);
}

fn busy_wait(duration: Duration) {
    let end = Instant::now() + duration;
    while Instant::now() < end {
        core::hint::spin_loop();
    }
}

// ---- Declared reads/writes through cx, driven by the real schedule ----------

include!("access_and_scheduling.rs");
include!("isolation_and_ordering.rs");
include!("lifecycle.rs");
