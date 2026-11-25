use super::*;
use acacia_behavior::BehaviorRuntimeSet;
use acacia_behavior_ffi as behavior;
use acacia_script_cs::ffi::time;
use acacia_script_cs::ffi::world_ptr::enter_world;
use acacia_script_cs::hosting::managed_fn::ManagedFn;
use acacia_script_cs::systems::script_fixed_update;
use acacia_script_cs::types::{FfiEntity, FfiScriptTypeId};
use acacia_scripting_core::time::TimeResource;

const BRAIN: &str = "ScriptTestAssembly.BehaviorLifecycleBrain";
const HELPER: &str = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
const DELTA: f32 = 0.016;

#[cfg(all(feature = "acacia-graph", feature = "test-support"))]
#[path = "behavior_authored.rs"]
mod behavior_authored;
#[path = "behavior_regions.rs"]
mod behavior_regions;

pub(super) fn retain_exports() {
    std::hint::black_box(behavior::acacia_behavior_create as *const ());
    std::hint::black_box(behavior::acacia_behavior_destroy as *const ());
    std::hint::black_box(behavior::acacia_behavior_tick as *const ());
    std::hint::black_box(behavior::acacia_behavior_step as *const ());
    std::hint::black_box(behavior::acacia_behavior_configure_clock as *const ());
    std::hint::black_box(behavior::acacia_behavior_post_feedback as *const ());
    std::hint::black_box(behavior::acacia_behavior_resume_condition as *const ());
    std::hint::black_box(behavior::acacia_behavior_resume_task as *const ());
    std::hint::black_box(behavior::acacia_behavior_resume_action as *const ());
    std::hint::black_box(behavior::acacia_behavior_continue_event as *const ());
    std::hint::black_box(behavior::acacia_behavior_cancel as *const ());
    std::hint::black_box(behavior::acacia_behavior_reset as *const ());
    std::hint::black_box(behavior::acacia_behavior_stop as *const ());
    std::hint::black_box(behavior::acacia_behavior_set_paused as *const ());
    std::hint::black_box(behavior::acacia_behavior_force_state as *const ());
    std::hint::black_box(behavior::acacia_behavior_swap as *const ());
    std::hint::black_box(behavior::acacia_behavior_get_state as *const ());
    std::hint::black_box(behavior::acacia_behavior_snapshot_len as *const ());
    std::hint::black_box(behavior::acacia_behavior_snapshot_copy as *const ());
    // `AgentBrain` reads the step it advances on from these.
    std::hint::black_box(time::acacia_time_get_frame_count as *const ());
    std::hint::black_box(time::acacia_time_get_fixed_tick_count as *const ());
}

/// Resolves one `TestHelper` export.
///
/// # Safety
///
/// `F` must be the export's exact native signature, as
/// [`CoreClrRuntime::get_function_pointer`] requires.
unsafe fn resolve<F: ManagedFn>(runtime: &CoreClrRuntime, assembly_dll: &Path, name: &str) -> F {
    // SAFETY: the caller passes the export's exact signature.
    unsafe { runtime.get_function_pointer(assembly_dll, HELPER, name) }
        .unwrap_or_else(|error| panic!("{name} must be resolvable: {error:?}"))
}

struct Brain {
    world: World,
    entity: acacia_core::Entity,
    type_id: ScriptTypeId,
    gc_handle: u64,
    take_events: unsafe extern "C" fn(*mut u8, i32) -> i32,
    set_enabled: extern "C" fn(u64, i32) -> i32,
    stop_throwing: extern "C" fn(u64) -> i32,
    restart: extern "C" fn(u64) -> i32,
    swap: extern "C" fn(u64) -> i32,
    throw_on_exit: extern "C" fn(i32),
    tick: extern "C" fn(u64) -> i32,
    configure_clock: extern "C" fn(u64, i32, u32) -> i32,
    post_feedback: extern "C" fn(u64, u64, u32, u64) -> i32,
    rejected_ticks: extern "C" fn(u64) -> i32,
    last_leaf_delta: extern "C" fn() -> f32,
}

impl Brain {
    fn new(runtime: &CoreClrRuntime, assembly_dll: &Path) -> Self {
        Self::created_by(runtime, assembly_dll, "CreateBehaviorLifecycleBrain")
    }

    fn created_by(runtime: &CoreClrRuntime, assembly_dll: &Path, factory: &str) -> Self {
        // SAFETY: `factory` names an `[UnmanagedCallersOnly]` method with exactly this
        // signature, it takes no arguments, and the shared runtime stays loaded.
        let create: extern "C" fn() -> u64 = unsafe { resolve(runtime, assembly_dll, factory) };
        let gc_handle = create();
        assert_ne!(gc_handle, 0);

        let mut world = World::new();
        insert_dispatcher(&mut world, proxy_dispatcher(runtime, assembly_dll));
        world.insert_resource(ScriptTypeMap::new());
        world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
            assembly_dll,
        )));
        world.register_clonable_component::<BehaviorRuntimeSet>("BehaviorRuntimeSet");
        world.insert_resource(TimeResource::default());

        let entity = world.spawn();
        let type_id = managed_script_type_id(BRAIN);
        let fields = woven_field_map_entries(assembly_dll)
            .into_iter()
            .find(|entry| entry.type_id == type_id.0)
            .expect("the woven brain must have a field map entry");
        let mask = CallbackMask(
            CallbackMask::CB_UPDATE
                | CallbackMask::CB_FIXED
                | CallbackMask::CB_ON_ENABLE
                | CallbackMask::CB_ON_DISABLE
                | CallbackMask::CB_DESTROY,
        );
        register_script_type(&mut world, type_id, BRAIN, mask);
        add_script_slot(&mut world, entity, type_id, gc_handle, mask, false, true);
        add_script_field_blob(
            &mut world,
            entity,
            type_id,
            &fields.default_blob,
            fields.blob_alignment as usize,
        );
        // SAFETY: `AssignBehaviorLifecycleBrainGraph` is an `[UnmanagedCallersOnly]` method with
        // exactly this signature, it takes a plain handle, and the shared runtime stays loaded.
        let assign_graph: extern "C" fn(u64) -> i32 =
            unsafe { resolve(runtime, assembly_dll, "AssignBehaviorLifecycleBrainGraph") };
        enter_world(&mut world, |_| {
            assert_eq!(assign_graph(gc_handle), 0, "the brain must take its graph");
        })
        .expect("managed operation must bind the world");
        acacia_script_cs::systems::script_active_transitions(&mut world);

        // SAFETY: each export is an `[UnmanagedCallersOnly]` method with exactly the signature
        // of the field it fills; all take plain values except `TakeBehaviorLifecycleEvents`,
        // which writes within the length it is given. The shared runtime stays loaded.
        unsafe {
            Self {
                world,
                entity,
                type_id,
                gc_handle,
                take_events: resolve(runtime, assembly_dll, "TakeBehaviorLifecycleEvents"),
                set_enabled: resolve(runtime, assembly_dll, "SetBehaviorLifecycleBrainEnabled"),
                stop_throwing: resolve(
                    runtime,
                    assembly_dll,
                    "StopBehaviorLifecycleBrainWithThrowingCallback",
                ),
                restart: resolve(runtime, assembly_dll, "RestartBehaviorLifecycleBrain"),
                swap: resolve(runtime, assembly_dll, "SwapBehaviorLifecycleBrain"),
                throw_on_exit: resolve(runtime, assembly_dll, "ThrowOnBehaviorLifecycleExit"),
                tick: resolve(runtime, assembly_dll, "TickBehaviorLifecycleBrain"),
                configure_clock: resolve(
                    runtime,
                    assembly_dll,
                    "ConfigureBehaviorLifecycleBrainClock",
                ),
                post_feedback: resolve(runtime, assembly_dll, "PostBehaviorLifecycleFeedback"),
                rejected_ticks: resolve(
                    runtime,
                    assembly_dll,
                    "BehaviorLifecycleBrainRejectedTicks",
                ),
                last_leaf_delta: resolve(runtime, assembly_dll, "BehaviorLifecycleLastLeafDelta"),
            }
        }
    }

    fn update(&mut self) -> Vec<String> {
        self.world.resource_mut::<TimeResource>().frame_count += 1;
        self.same_frame_update()
    }

    fn same_frame_update(&mut self) -> Vec<String> {
        script_update(&mut self.world, DELTA);
        self.events()
    }

    fn fixed_update(&mut self) -> Vec<String> {
        self.world.resource_mut::<TimeResource>().fixed_tick_count += 1;
        script_fixed_update(&mut self.world, DELTA);
        self.events()
    }

    fn configure(&mut self, clock: i32, tick_interval: u32) {
        let status = self
            .within_world(|brain| (brain.configure_clock)(brain.gc_handle, clock, tick_interval));
        assert_eq!(status, 0, "the clock configuration must be accepted");
    }

    fn post(&mut self, execution: u64, value: u64) -> i32 {
        self.within_world(|brain| (brain.post_feedback)(brain.gc_handle, execution, 7, value))
    }

    fn rejected(&mut self) -> i32 {
        self.within_world(|brain| (brain.rejected_ticks)(brain.gc_handle))
    }

    fn script_tick(&mut self) -> i32 {
        self.within_world(|brain| (brain.tick)(brain.gc_handle))
    }

    fn events(&self) -> Vec<String> {
        let mut buffer = vec![0u8; 4096];
        // SAFETY: `buffer` is writable for the length passed.
        let length = unsafe { (self.take_events)(buffer.as_mut_ptr(), buffer.len() as i32) };
        assert!(length >= 0, "event buffer must hold the recorded events");
        buffer.truncate(length as usize);
        String::from_utf8(buffer)
            .unwrap()
            .split('\n')
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// Runs `operation` with the brain's world bound as the script world. The world is lent to
    /// the binding for the call, so `operation` reaches it only through the exports, as managed
    /// code does.
    fn within_world<T>(&mut self, operation: impl FnOnce(&Self) -> T) -> T {
        let mut world = std::mem::take(&mut self.world);
        let result = enter_world(&mut world, |_| operation(self))
            .expect("managed operation must bind the world");
        self.world = world;
        result
    }

    fn native_instances(&self) -> usize {
        self.world
            .get_component::<BehaviorRuntimeSet>(self.entity)
            .map_or(0, |set| set.len())
    }
}

/// Splits `quick:7` or `task:Hold:Cancelled:Running:7` into its shape and execution.
fn identity(event: &str) -> (&str, u64) {
    let (shape, id) = event.rsplit_once(':').expect("event carries an execution");
    (shape, id.parse().expect("execution is a number"))
}

fn shapes(events: &[String]) -> Vec<&str> {
    events
        .iter()
        .map(|event| match event.rsplit_once(':') {
            Some((shape, id)) if id.parse::<u64>().is_ok() => shape,
            _ => event.as_str(),
        })
        .collect()
}

fn execution_of(events: &[String], prefix: &str) -> u64 {
    let event = events
        .iter()
        .find(|event| event.starts_with(prefix))
        .unwrap_or_else(|| panic!("no {prefix} event in {events:?}"));
    identity(event).1
}

#[test]
fn agent_brain_follows_the_execution_contract_through_the_script_lifecycle() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let mut brain = Brain::new(runtime, &assembly_dll);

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
    assert_eq!(
        brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 0)),
        0
    );
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    let disabled = brain.events();
    assert_eq!(
        shapes(&disabled),
        ["task:Hold:Disabled:Running", "leave:Busy"]
    );
    assert_eq!(execution_of(&disabled, "task:Hold"), hold);
    assert!(
        brain.update().is_empty(),
        "a disabled brain must not evaluate"
    );

    // Enabling starts a new execution with new identities.
    assert_eq!(
        brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 1)),
        0
    );
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    assert!(brain.update().is_empty());
    let restarted = brain.update();
    let second_hold = execution_of(&restarted, "hold");
    assert!(second_hold > hold, "re-enabling must not reuse an identity");

    // The hierarchy path reaches the same contract.
    brain.world.set_active(brain.entity, false);
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    assert_eq!(
        shapes(&brain.events()),
        ["task:Hold:Disabled:Running", "leave:Busy"]
    );
    brain.world.set_active(brain.entity, true);
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    assert!(brain.update().is_empty());
    let third_hold = execution_of(&brain.update(), "hold");
    assert!(third_hold > second_hold);

    // A throwing exit callback surfaces after the teardown has finished.
    assert_eq!(
        brain.within_world(|brain| (brain.stop_throwing)(brain.gc_handle)),
        1
    );
    assert_eq!(
        shapes(&brain.events()),
        ["task:Hold:Cancelled:Running", "leave:Busy"]
    );
    assert!(
        brain.update().is_empty(),
        "a stopped execution stays stopped until it is restarted"
    );

    assert_eq!(
        brain.within_world(|brain| (brain.restart)(brain.gc_handle)),
        0
    );
    assert!(brain.update().is_empty());
    let fourth_hold = execution_of(&brain.update(), "hold");
    assert!(fourth_hold > third_hold);

    // Restarting a disabled brain waits for the enable, while an explicit stop outlives it.
    assert_eq!(
        brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 0)),
        0
    );
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    assert_eq!(
        shapes(&brain.events()),
        ["task:Hold:Disabled:Running", "leave:Busy"]
    );
    const STOPPED: i32 = 1;
    assert_eq!(
        brain.within_world(|brain| (brain.restart)(brain.gc_handle)),
        STOPPED
    );
    assert_eq!(
        brain.within_world(|brain| (brain.stop_throwing)(brain.gc_handle)),
        0
    );
    assert_eq!(
        brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 1)),
        0
    );
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    assert!(brain.update().is_empty());
    assert!(brain.update().is_empty());
    assert_eq!(
        brain.within_world(|brain| (brain.restart)(brain.gc_handle)),
        0
    );
    assert!(brain.update().is_empty());
    let fifth_hold = execution_of(&brain.update(), "hold");
    assert!(fifth_hold > fourth_hold);

    // Replacement tears the old graph down before the new one activates.
    assert_eq!(brain.within_world(|brain| (brain.swap)(brain.gc_handle)), 0);
    assert_eq!(
        shapes(&brain.update()),
        ["task:Hold:Replaced:Running", "leave:Busy"]
    );
    let replaced = brain.update();
    assert_eq!(
        shapes(&replaced),
        ["quick", "task:Quick:Completed:Success", "hold"]
    );
    assert!(execution_of(&replaced, "hold") > fifth_hold);

    // Destroying the owner releases the native execution without any managed notification, even
    // with a callback armed to throw.
    (brain.throw_on_exit)(1);
    assert_eq!(brain.native_instances(), 1);
    assert_eq!(
        brain.within_world(|brain| acacia_script_cs::ffi::script::acacia_script_detach(
            FfiEntity::from(brain.entity),
            FfiScriptTypeId(brain.type_id.0),
        )),
        acacia_script_cs::StatusCode::Ok
    );
    (brain.throw_on_exit)(0);
    assert_eq!(brain.native_instances(), 0);
    assert!(
        brain
            .world
            .get_component::<BehaviorRuntimeSet>(brain.entity)
            .is_none()
    );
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
    let mut brain = Brain::new(runtime, &assembly_dll);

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
    assert_eq!(
        shapes(&delivered),
        ["feedback:7:11", "feedback:7:12", "hold"]
    );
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
fn agent_brain_runs_a_typed_task_through_the_script_lifecycle() {
    const QUEUED: i32 = 0;
    const STALE: i32 = 1;

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let mut brain = Brain::created_by(runtime, &assembly_dll, "CreateBehaviorTypedTaskBrain");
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
    assert_eq!(
        shapes(&brain.update()),
        ["hook:7:11", "feedback:7:11", "tick:3"]
    );

    // Disabling exits the task once, ahead of the brain's event.
    assert_eq!(
        brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 0)),
        0
    );
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    let disabled = brain.events();
    assert_eq!(
        shapes(&disabled),
        ["exit:Disabled", "task:script-test.hold:Disabled:Running"]
    );
    assert_eq!(execution_of(&disabled, "exit"), held);
    assert_eq!(brain.post(held, 13), STALE);

    // Enabling starts a new activation: a new execution, and a new instance with clean state.
    assert_eq!(
        brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 1)),
        0
    );
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    let restarted = brain.update();
    assert_eq!(shapes(&restarted), ["enter:typed:2", "tick:1"]);
    let reentered = execution_of(&restarted, "enter");
    assert_ne!(reentered, held);

    // Replacing the graph exits the task, then the method leaves of the new graph take over.
    assert_eq!(brain.within_world(|brain| (brain.swap)(brain.gc_handle)), 0);
    let replaced = brain.update();
    assert_eq!(
        shapes(&replaced)[..2],
        ["exit:Replaced", "task:script-test.hold:Replaced:Running"]
    );
    assert_eq!(execution_of(&replaced, "exit"), reentered);
}

#[test]
fn agent_brain_refuses_a_task_with_an_unresolved_asset_before_it_runs() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    // SAFETY: the probe is an `[UnmanagedCallersOnly]` method with exactly this signature, and
    // the shared runtime stays loaded.
    let assign: extern "C" fn(u64) -> i32 =
        unsafe { resolve(runtime, &assembly_dll, "AssignBehaviorUnboundTaskGraph") };

    let mut brain = Brain::created_by(runtime, &assembly_dll, "CreateBehaviorUnboundTaskBrain");
    assert_eq!(brain.within_world(|brain| assign(brain.gc_handle)), 1);
    assert!(
        brain.update().is_empty(),
        "a graph that does not bind must not run"
    );
    assert_eq!(brain.native_instances(), 0);
}
