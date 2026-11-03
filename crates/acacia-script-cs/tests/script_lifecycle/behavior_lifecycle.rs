use super::*;
use acacia_behavior::BehaviorRuntimeSet;
use acacia_script_cs::ffi::behavior;
use acacia_script_cs::types::{FfiEntity, FfiScriptTypeId};

const BRAIN: &str = "ScriptTestAssembly.BehaviorLifecycleBrain";
const HELPER: &str = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

pub(super) fn retain_exports() {
    std::hint::black_box(behavior::acacia_behavior_create as *const ());
    std::hint::black_box(behavior::acacia_behavior_destroy as *const ());
    std::hint::black_box(behavior::acacia_behavior_tick as *const ());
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
}

struct Brain {
    world: World,
    entity: acacia_core::Entity,
    type_id: ScriptTypeId,
    gc_handle: u64,
    take_events: extern "C" fn(*mut u8, i32) -> i32,
    set_enabled: extern "C" fn(u64, i32) -> i32,
    stop_throwing: extern "C" fn(u64) -> i32,
    restart: extern "C" fn(u64) -> i32,
    swap: extern "C" fn(u64) -> i32,
    throw_on_exit: extern "C" fn(i32),
}

impl Brain {
    fn new(runtime: &CoreClrRuntime, assembly_dll: &Path) -> Self {
        let resolve = |name: &str| {
            runtime
                .get_function_pointer(assembly_dll, HELPER, name)
                .unwrap_or_else(|error| panic!("{name} must be resolvable: {error:?}"))
        };
        let create: extern "C" fn() -> u64 =
            unsafe { std::mem::transmute(resolve("CreateBehaviorLifecycleBrain")) };
        let gc_handle = create();
        assert_ne!(gc_handle, 0);

        let mut world = World::new();
        insert_dispatcher(&mut world, proxy_dispatcher(runtime, assembly_dll));
        world.insert_resource(ScriptTypeMap::new());
        world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
            assembly_dll,
        )));
        world.register_clonable_component::<BehaviorRuntimeSet>("BehaviorRuntimeSet");

        let entity = world.spawn();
        let type_id = managed_script_type_id(BRAIN);
        let mask = CallbackMask(
            CallbackMask::CB_UPDATE
                | CallbackMask::CB_ON_ENABLE
                | CallbackMask::CB_ON_DISABLE
                | CallbackMask::CB_DESTROY,
        );
        register_script_type(&mut world, type_id, BRAIN, mask);
        add_script_slot(&mut world, entity, type_id, gc_handle, mask, false, true);
        bind_script_attachments(&mut world, [(entity, type_id)]);
        acacia_script_cs::systems::script_active_transitions(&mut world);

        let take_events: extern "C" fn(*mut u8, i32) -> i32 =
            unsafe { std::mem::transmute(resolve("TakeBehaviorLifecycleEvents")) };
        let set_enabled: extern "C" fn(u64, i32) -> i32 =
            unsafe { std::mem::transmute(resolve("SetBehaviorLifecycleBrainEnabled")) };
        let stop_throwing: extern "C" fn(u64) -> i32 = unsafe {
            std::mem::transmute(resolve("StopBehaviorLifecycleBrainWithThrowingCallback"))
        };
        let restart: extern "C" fn(u64) -> i32 =
            unsafe { std::mem::transmute(resolve("RestartBehaviorLifecycleBrain")) };
        let swap: extern "C" fn(u64) -> i32 =
            unsafe { std::mem::transmute(resolve("SwapBehaviorLifecycleBrain")) };
        let throw_on_exit: extern "C" fn(i32) =
            unsafe { std::mem::transmute(resolve("ThrowOnBehaviorLifecycleExit")) };
        Self {
            world,
            entity,
            type_id,
            gc_handle,
            take_events,
            set_enabled,
            stop_throwing,
            restart,
            swap,
            throw_on_exit,
        }
    }

    fn update(&mut self) -> Vec<String> {
        script_update(&mut self.world, 0.016);
        self.events()
    }

    fn events(&self) -> Vec<String> {
        let mut buffer = vec![0u8; 4096];
        let length = (self.take_events)(buffer.as_mut_ptr(), buffer.len() as i32);
        assert!(length >= 0, "event buffer must hold the recorded events");
        buffer.truncate(length as usize);
        String::from_utf8(buffer)
            .unwrap()
            .split('\n')
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }

    fn within_world<T>(&mut self, operation: impl FnOnce(&Self) -> T) -> T {
        let _guard =
            acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut self.world as *mut World)
                .expect("managed operation must enter the world pointer");
        operation(self)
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
    assert!(brain
        .world
        .get_component::<BehaviorRuntimeSet>(brain.entity)
        .is_none());
    assert!(brain.events().is_empty());
}
