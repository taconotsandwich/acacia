#![cfg(not(target_arch = "wasm32"))]

use std::path::{Path, PathBuf};
use std::sync::{MutexGuard, OnceLock};

use acacia_behavior::BehaviorRuntimeSet;
use acacia_ecs::world::World;
use acacia_script_cs::dispatch::ScriptDispatcher;
use acacia_script_cs::hosting::bridge::CoreClrHost;
use acacia_script_cs::hosting::runtime::CoreClrRuntime;
use acacia_script_cs::systems::script_update;
use acacia_script_cs::test_harness::{
    CoreClrTestHost, attach_script_field_blob as add_script_field_blob, attach_script_slot as add_script_slot,
    install_fixture_world, managed_script_type_id, register_script_type,
};
use acacia_script_cs::types::{FfiEntity, FfiScriptTypeId};
use acacia_script_fields::field_map::{FieldBlobEntry, FieldMapResource};
use acacia_scripting_build::script_test_assembly::{
    ScriptTestAssemblyPaths, build_script_test_assembly, emit_script_test_metadata,
};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::script_type_map::ScriptTypeMap;

mod behavior_regions;
mod fixture;
use fixture::*;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn staged_paths() -> &'static ScriptTestAssemblyPaths {
    static PATHS: OnceLock<ScriptTestAssemblyPaths> = OnceLock::new();
    PATHS.get_or_init(|| {
        acacia_behavior_ffi::register();
        build_script_test_assembly(&workspace_root()).expect("stage ScriptTestAssembly")
    })
}

fn build_and_get_paths() -> (PathBuf, PathBuf) {
    let paths = staged_paths();
    (paths.assembly_dll.clone(), paths.runtime_config.clone())
}

fn woven_metadata_dir(_assembly_dll: &Path) -> PathBuf {
    static BIN_OUTPUT: OnceLock<PathBuf> = OnceLock::new();
    BIN_OUTPUT
        .get_or_init(|| {
            emit_script_test_metadata(&workspace_root(), staged_paths(), "aggregate-lifecycle-field-map", true)
                .expect("Weaver metadata extraction must accept the exact woven fixture")
        })
        .clone()
}

fn woven_field_map_entries(assembly_dll: &Path) -> Vec<FieldBlobEntry> {
    static ENTRIES: OnceLock<Vec<FieldBlobEntry>> = OnceLock::new();
    ENTRIES
        .get_or_init(|| {
            acacia_script_fields::field_map::load_field_map(&woven_metadata_dir(assembly_dll).join("field_map.bin"))
                .expect("field_map.bin emitted for the woven fixture must load")
                .script_types
        })
        .clone()
}

fn test_host() -> &'static CoreClrTestHost {
    let (_, config) = build_and_get_paths();
    CoreClrTestHost::shared(&config).expect("CoreCLR host init should succeed")
}

fn shared_host() -> &'static CoreClrHost {
    test_host().host()
}

fn serial() -> MutexGuard<'static, ()> {
    test_host().serial()
}

fn proxy_dispatcher(_runtime: &CoreClrRuntime, assembly_dll: &Path) -> ScriptDispatcher {
    test_host()
        .proxy_dispatcher(assembly_dll)
        .expect("ProxyDispatchPacket must be resolvable")
}

fn insert_dispatcher(world: &mut World, dispatcher: ScriptDispatcher) {
    acacia_behavior_ffi::register();
    install_fixture_world(world, dispatcher);
}

#[test]
fn agent_brain_follows_the_execution_contract_through_the_script_lifecycle() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let mut brain = Brain::new(runtime, &assembly_dll, LIFECYCLE_GRAPH);

    // The first tick only enters the root state; the next starts its body.
    assert!(brain.update().is_empty());
    let started = brain.update();
    assert_eq!(
        shapes(&started),
        ["quick", "task:Quick:Completed:Success", "hold"],
        "an immediately successful task exits once, in order, before its sibling starts"
    );
    let quick = execution_of(&started, "quick");
    assert_eq!(execution_of(&started, "task:Quick"), quick);
    let hold = execution_of(&started, "hold");
    assert_ne!(hold, quick);
    assert_eq!(execution_of(&brain.update(), "hold"), hold);
    assert_eq!(brain.native_instances(), 1);

    // Disabling the component ends the execution, because it would stop receiving ticks.
    assert_eq!(brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 0)), 0);
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    let disabled = brain.events();
    assert_eq!(shapes(&disabled), ["task:Hold:Disabled:Running", "leave:Busy"]);
    assert_eq!(execution_of(&disabled, "task:Hold"), hold);
    assert!(brain.update().is_empty(), "a disabled brain must not evaluate");

    // Enabling starts a new execution with new identities.
    assert_eq!(brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 1)), 0);
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    assert!(brain.update().is_empty());
    let restarted = brain.update();
    let second_hold = execution_of(&restarted, "hold");
    assert!(second_hold > hold, "re-enabling must not reuse an identity");

    // The hierarchy path reaches the same contract.
    brain.world.set_active(brain.entity, false);
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    assert_eq!(shapes(&brain.events()), ["task:Hold:Disabled:Running", "leave:Busy"]);
    brain.world.set_active(brain.entity, true);
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    assert!(brain.update().is_empty());
    let third_hold = execution_of(&brain.update(), "hold");
    assert!(third_hold > second_hold);

    // A throwing exit callback surfaces after the teardown has finished.
    assert_eq!(brain.within_world(|brain| (brain.stop_throwing)(brain.gc_handle)), 1);
    assert_eq!(shapes(&brain.events()), ["task:Hold:Cancelled:Running", "leave:Busy"]);
    assert!(
        brain.update().is_empty(),
        "a stopped execution stays stopped until it is restarted"
    );

    assert_eq!(brain.within_world(|brain| (brain.restart)(brain.gc_handle)), 0);
    assert!(brain.update().is_empty());
    let fourth_hold = execution_of(&brain.update(), "hold");
    assert!(fourth_hold > third_hold);

    // Restarting a disabled brain waits for the enable, while an explicit stop outlives it.
    assert_eq!(brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 0)), 0);
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    assert_eq!(shapes(&brain.events()), ["task:Hold:Disabled:Running", "leave:Busy"]);
    const STOPPED: i32 = 1;
    assert_eq!(brain.within_world(|brain| (brain.restart)(brain.gc_handle)), STOPPED);
    assert_eq!(brain.within_world(|brain| (brain.stop_throwing)(brain.gc_handle)), 0);
    assert_eq!(brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 1)), 0);
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    assert!(brain.update().is_empty());
    assert!(brain.update().is_empty());
    assert_eq!(brain.within_world(|brain| (brain.restart)(brain.gc_handle)), 0);
    assert!(brain.update().is_empty());
    let fifth_hold = execution_of(&brain.update(), "hold");
    assert!(fifth_hold > fourth_hold);

    // Replacement tears the old graph down before the new one activates.
    assert_eq!(brain.replace_graph(REPLACEMENT_GRAPH), 0);
    assert_eq!(shapes(&brain.update()), ["task:Hold:Replaced:Running", "leave:Busy"]);
    let replaced = brain.update();
    assert_eq!(shapes(&replaced), ["quick", "task:Quick:Completed:Success", "hold"]);
    assert!(execution_of(&replaced, "hold") > fifth_hold);

    // Destroying the owner releases the native execution without any managed notification, even
    // with a callback armed to throw.
    (brain.throw_on_exit)(1);
    assert_eq!(brain.native_instances(), 1);
    assert_eq!(
        brain.within_world(|brain| acacia_script_cs::ffi::script::acacia_script_detach(
            FfiEntity::from(brain.entity),
            FfiScriptTypeId(brain.type_id.value()),
        )),
        acacia_script_cs::StatusCode::Ok
    );
    (brain.throw_on_exit)(0);
    assert_eq!(brain.native_instances(), 0);
    assert!(brain.world.get_component::<BehaviorRuntimeSet>(brain.entity).is_none());
    assert!(brain.events().is_empty());
}

#[test]
fn agent_brain_owns_its_clock_and_feedback_through_the_script_lifecycle() {
    const MANUAL: i32 = 0;
    const FRAME: i32 = 1;
    const FIXED: i32 = 2;
    const QUEUED: i32 = 0;
    const STALE: i32 = 1;
    const REFUSED: i32 = 1;

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let mut brain = Brain::new(runtime, &assembly_dll, LIFECYCLE_GRAPH);

    assert!(brain.update().is_empty());
    let hold = execution_of(&brain.update(), "hold");

    // The frame update owns a default brain, so a script cannot advance it in the same frame.
    assert_eq!(brain.script_tick(), REFUSED);
    assert_eq!(brain.rejected(), 1);
    assert!(brain.events().is_empty());
    assert!(
        brain.same_frame_update().is_empty(),
        "a second update of one frame must not evaluate"
    );
    assert_eq!(brain.rejected(), 2);
    assert_eq!(execution_of(&brain.update(), "hold"), hold);

    // Outcomes wait for the next evaluation and arrive first, in order.
    assert_eq!(brain.post(hold, 11), QUEUED);
    assert_eq!(brain.post(hold, 12), QUEUED);
    assert_eq!(brain.post(hold + 1000, 13), STALE);
    assert!(brain.events().is_empty(), "posting must not run the graph");
    let delivered = brain.update();
    assert_eq!(shapes(&delivered), ["feedback:7:11", "feedback:7:12", "hold"]);
    assert_eq!(execution_of(&delivered, "feedback"), hold);

    // A lower rate evaluates less often and its leaves see the time it skipped.
    brain.configure(FRAME, 4);
    let evaluations = (0..8).map(|_| brain.update().len()).sum::<usize>();
    assert_eq!(evaluations, 2);
    let leaf_delta = (brain.last_leaf_delta)();
    assert!(
        (leaf_delta - 4.0 * DELTA).abs() < 1e-5,
        "a leaf must see the whole interval, not one frame: {leaf_delta}"
    );

    // The fixed update owns it now.
    brain.configure(FIXED, 1);
    assert!(brain.update().is_empty());
    assert_eq!(shapes(&brain.fixed_update()), ["hold"]);
    assert_eq!(brain.script_tick(), REFUSED);

    // A manual brain only advances when a script ticks it.
    let rejected = brain.rejected();
    brain.configure(MANUAL, 1);
    assert!(brain.update().is_empty());
    assert!(brain.fixed_update().is_empty());
    assert_eq!(
        brain.rejected(),
        rejected,
        "an automatic clock that does not own the brain leaves it alone"
    );
    assert_eq!(brain.script_tick(), 0);
    assert_eq!(shapes(&brain.events()), ["hold"]);
}

#[test]
fn a_leaf_of_an_agent_brain_calls_the_brain_that_runs_it() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let mut brain = Brain::new(runtime, &assembly_dll, LIFECYCLE_GRAPH);
    assert!(brain.update().is_empty());
    let hold = execution_of(&brain.update(), "hold");

    (brain.post_from_hold)(21);
    assert_eq!(shapes(&brain.update()), ["hold", "posted:Queued"]);
    let delivered = brain.update();
    assert_eq!(shapes(&delivered), ["feedback:7:21", "hold"]);
    assert_eq!(execution_of(&delivered, "feedback"), hold);

    brain.replace_graph_from_hold(REPLACEMENT_GRAPH);
    assert_eq!(shapes(&brain.update()), ["hold", "asked:True"]);
    assert_eq!(shapes(&brain.update()), ["task:Hold:Replaced:Running", "leave:Busy"]);
    assert_eq!(
        shapes(&brain.update()),
        ["quick", "task:Quick:Completed:Success", "hold"]
    );
    assert_eq!(brain.native_instances(), 1);
}

#[test]
fn agent_brain_runs_a_typed_task_through_the_script_lifecycle() {
    const QUEUED: i32 = 0;
    const STALE: i32 = 1;

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let mut brain = Brain::new(runtime, &assembly_dll, TYPED_HOLD_GRAPH);
    // SAFETY: the probe is an `[UnmanagedCallersOnly]` method with exactly this signature, and
    // the shared runtime stays loaded.
    let saw_owner: extern "C" fn(u64) -> i32 =
        unsafe { resolve(runtime, &assembly_dll, "BehaviorTypedTaskSawItsOwner") };

    // Values authored on the node and declared defaults reach the task; the root tree runs it now.
    let started = brain.update();
    assert_eq!(shapes(&started), ["enter:typed:2", "tick:1"]);
    let held = execution_of(&started, "enter");
    assert_eq!(execution_of(&started, "tick"), held);
    assert_eq!(saw_owner(brain.gc_handle), 1);
    assert!(((brain.last_leaf_delta)() - DELTA).abs() < 1e-5);
    assert_eq!(brain.native_instances(), 1);

    // One instance per activation, so its state carries from tick to tick.
    assert_eq!(shapes(&brain.update()), ["tick:2"]);

    // The task's hook sees an outcome before the brain's event, and only its own execution gets one.
    assert_eq!(brain.post(held, 11), QUEUED);
    assert_eq!(brain.post(held + 1000, 12), STALE);
    assert_eq!(shapes(&brain.update()), ["hook:7:11", "feedback:7:11", "tick:3"]);

    // Disabling exits the task once, ahead of the brain's event.
    assert_eq!(brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 0)), 0);
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    let disabled = brain.events();
    assert_eq!(
        shapes(&disabled),
        ["exit:Disabled", "task:script-test.hold:Disabled:Running"]
    );
    assert_eq!(execution_of(&disabled, "exit"), held);
    assert_eq!(brain.post(held, 13), STALE);

    // Enabling starts a new activation: a new execution, and a new instance with clean state.
    assert_eq!(brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 1)), 0);
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    let restarted = brain.update();
    assert_eq!(shapes(&restarted), ["enter:typed:2", "tick:1"]);
    let reentered = execution_of(&restarted, "enter");
    assert_ne!(reentered, held);

    // Replacing the graph exits the task, then the method leaves of the new graph take over.
    assert_eq!(brain.replace_graph(REPLACEMENT_GRAPH), 0);
    let replaced = brain.update();
    assert_eq!(
        shapes(&replaced)[..2],
        ["exit:Replaced", "task:script-test.hold:Replaced:Running"]
    );
    assert_eq!(execution_of(&replaced, "exit"), reentered);
}

#[test]
fn agent_brain_refuses_a_task_with_an_unresolved_asset_before_it_runs() {
    const UNRESOLVED_GRAPH_FIELD: i32 = 2;

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    // SAFETY: the probe is an `[UnmanagedCallersOnly]` method with exactly this signature, and
    // the shared runtime stays loaded.
    let assign: extern "C" fn(u64) -> i32 = unsafe { resolve(runtime, &assembly_dll, "AssignAuthoredBehaviorGraph") };

    // The import knew the asset the task names; the runtime has no such asset.
    let mut brain = Brain::new(runtime, &assembly_dll, UNRESOLVED_HOLD_GRAPH);
    assert_eq!(
        brain.within_world(|brain| assign(brain.gc_handle)),
        UNRESOLVED_GRAPH_FIELD
    );
    assert!(brain.update().is_empty(), "a graph that does not bind must not run");
    assert_eq!(brain.native_instances(), 0);
}
