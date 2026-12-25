use super::*;
use acacia_script_cs::ffi::world_ptr::enter_world;
use acacia_script_cs::hosting::managed_fn::ManagedFn;
use acacia_script_cs::systems::script_fixed_update;
use acacia_script_time::time::TimeSnapshot;

const BRAIN: &str = "ScriptTestAssembly.BehaviorLifecycleBrain";
const HELPER: &str = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
pub const DELTA: f32 = 0.016;

// The graph assets the lifecycle tests run: the bytes an import writes for graphs authored from
// the editor schema and compiled with `BehaviorGraphCompiler`. `behavior_authored` in
// `acacia-editor-integration` authors and compiles each again and fails when a file here differs;
// `ACACIA_UPDATE_SERIALIZATION_FIXTURES=1` rewrites them.

/// One state machine whose initial state `Busy` runs `Quick`, then `Hold`, and calls `LeaveBusy` on
/// exit.
pub const LIFECYCLE_GRAPH: &[u8] = include_bytes!("graphs/lifecycle.aval");
/// [`LIFECYCLE_GRAPH`] with its initial state named `Replacement`.
pub const REPLACEMENT_GRAPH: &[u8] = include_bytes!("graphs/replacement.aval");
/// A root tree that runs the typed hold task labelled `typed`, its speed left to its declared
/// default and its `Graph` field naming no asset.
pub const TYPED_HOLD_GRAPH: &[u8] = include_bytes!("graphs/typed_hold.aval");
/// [`TYPED_HOLD_GRAPH`] with its `Graph` field naming an asset the runtime does not have.
pub const UNRESOLVED_HOLD_GRAPH: &[u8] = include_bytes!("graphs/unresolved_hold.aval");
/// A gameplay machine and a body machine under one root `Parallel`. The gameplay machine's
/// `Attacking` runs the typed hold task labelled `regions`, and leaves when `AttackFinished` holds or
/// that task succeeds; the body pivots when `BodyPivot` holds.
pub const REGIONS_GRAPH: &[u8] = include_bytes!("graphs/regions.aval");

/// Resolves one `TestHelper` export.
///
/// # Safety
///
/// `F` must be the export's exact native signature, as
/// [`CoreClrRuntime::get_function_pointer`] requires.
pub unsafe fn resolve<F: ManagedFn>(runtime: &CoreClrRuntime, assembly_dll: &Path, name: &str) -> F {
    // SAFETY: the caller passes the export's exact signature.
    unsafe { runtime.get_function_pointer(assembly_dll, HELPER, name) }
        .unwrap_or_else(|error| panic!("{name} must be resolvable: {error:?}"))
}

pub struct Brain {
    pub world: World,
    /// The clock `world` holds: each update writes it there before it runs.
    pub clock: TimeSnapshot,
    pub entity: acacia_core::Entity,
    pub type_id: ScriptTypeId,
    pub gc_handle: u64,
    pub take_events: unsafe extern "C" fn(*mut u8, i32) -> i32,
    pub set_enabled: extern "C" fn(u64, i32) -> i32,
    pub stop_throwing: extern "C" fn(u64) -> i32,
    pub restart: extern "C" fn(u64) -> i32,
    load_graph: unsafe extern "C" fn(*const u8, i32) -> i32,
    swap: extern "C" fn(u64) -> i32,
    pub throw_on_exit: extern "C" fn(i32),
    pub tick: extern "C" fn(u64) -> i32,
    pub configure_clock: extern "C" fn(u64, i32, u32) -> i32,
    pub post_feedback: extern "C" fn(u64, u64, u32, u64) -> i32,
    pub post_from_hold: extern "C" fn(u64),
    swap_from_hold: extern "C" fn(),
    pub rejected_ticks: extern "C" fn(u64) -> i32,
    pub last_leaf_delta: extern "C" fn() -> f32,
}

impl Brain {
    /// A brain that runs `graph`, the asset bytes an import of an authored graph writes.
    pub fn new(runtime: &CoreClrRuntime, assembly_dll: &Path, graph: &[u8]) -> Self {
        // SAFETY: `CacheAuthoredBehaviorGraph` is an `[UnmanagedCallersOnly]` method with exactly
        // this signature, and the shared runtime stays loaded.
        let load_graph = unsafe { resolve(runtime, assembly_dll, "CacheAuthoredBehaviorGraph") };
        load(load_graph, graph);
        // SAFETY: `CreateAuthoredBehaviorBrain` is an `[UnmanagedCallersOnly]` method with exactly
        // this signature, it takes no arguments, and the shared runtime stays loaded.
        let create: extern "C" fn() -> u64 = unsafe { resolve(runtime, assembly_dll, "CreateAuthoredBehaviorBrain") };
        let gc_handle = create();
        assert_ne!(gc_handle, 0);

        let mut world = World::new();
        insert_dispatcher(&mut world, proxy_dispatcher(runtime, assembly_dll));
        world.insert_resource(ScriptTypeMap::new());
        world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(assembly_dll)));
        world.register_component::<BehaviorRuntimeSet>("BehaviorRuntimeSet");
        let clock = TimeSnapshot::default();
        world.insert_resource(clock.to_time());

        let entity = world.spawn();
        let type_id = managed_script_type_id(BRAIN);
        let fields = woven_field_map_entries(assembly_dll)
            .into_iter()
            .find(|entry| entry.type_id == type_id.value())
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
                clock,
                entity,
                type_id,
                gc_handle,
                take_events: resolve(runtime, assembly_dll, "TakeBehaviorLifecycleEvents"),
                set_enabled: resolve(runtime, assembly_dll, "SetBehaviorLifecycleBrainEnabled"),
                stop_throwing: resolve(runtime, assembly_dll, "StopBehaviorLifecycleBrainWithThrowingCallback"),
                restart: resolve(runtime, assembly_dll, "RestartBehaviorLifecycleBrain"),
                load_graph,
                swap: resolve(runtime, assembly_dll, "SwapBehaviorLifecycleBrain"),
                throw_on_exit: resolve(runtime, assembly_dll, "ThrowOnBehaviorLifecycleExit"),
                tick: resolve(runtime, assembly_dll, "TickBehaviorLifecycleBrain"),
                configure_clock: resolve(runtime, assembly_dll, "ConfigureBehaviorLifecycleBrainClock"),
                post_feedback: resolve(runtime, assembly_dll, "PostBehaviorLifecycleFeedback"),
                post_from_hold: resolve(runtime, assembly_dll, "PostBehaviorFeedbackFromHold"),
                swap_from_hold: resolve(runtime, assembly_dll, "SwapBehaviorGraphFromHold"),
                rejected_ticks: resolve(runtime, assembly_dll, "BehaviorLifecycleBrainRejectedTicks"),
                last_leaf_delta: resolve(runtime, assembly_dll, "BehaviorLifecycleLastLeafDelta"),
            }
        }
    }

    /// Replaces the running graph with `graph`; 0 means the brain took it.
    pub fn replace_graph(&mut self, graph: &[u8]) -> i32 {
        load(self.load_graph, graph);
        self.within_world(|brain| (brain.swap)(brain.gc_handle))
    }

    /// Has the next hold replace the running graph with `graph`.
    pub fn replace_graph_from_hold(&mut self, graph: &[u8]) {
        load(self.load_graph, graph);
        (self.swap_from_hold)();
    }

    pub fn update(&mut self) -> Vec<String> {
        self.clock.frame_count += 1;
        self.world.insert_resource(self.clock.to_time());
        self.same_frame_update()
    }

    pub fn same_frame_update(&mut self) -> Vec<String> {
        script_update(&mut self.world, DELTA);
        self.events()
    }

    pub fn fixed_update(&mut self) -> Vec<String> {
        self.clock.fixed_tick_count += 1;
        self.world.insert_resource(self.clock.to_time());
        script_fixed_update(&mut self.world, DELTA);
        self.events()
    }

    pub fn configure(&mut self, clock: i32, tick_interval: u32) {
        let status = self.within_world(|brain| (brain.configure_clock)(brain.gc_handle, clock, tick_interval));
        assert_eq!(status, 0, "the clock configuration must be accepted");
    }

    pub fn post(&mut self, execution: u64, value: u64) -> i32 {
        self.within_world(|brain| (brain.post_feedback)(brain.gc_handle, execution, 7, value))
    }

    pub fn rejected(&mut self) -> i32 {
        self.within_world(|brain| (brain.rejected_ticks)(brain.gc_handle))
    }

    pub fn script_tick(&mut self) -> i32 {
        self.within_world(|brain| (brain.tick)(brain.gc_handle))
    }

    pub fn events(&self) -> Vec<String> {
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
    pub fn within_world<T>(&mut self, operation: impl FnOnce(&Self) -> T) -> T {
        let mut world = std::mem::take(&mut self.world);
        let result = enter_world(&mut world, |_| operation(self)).expect("managed operation must bind the world");
        self.world = world;
        result
    }

    pub fn native_instances(&self) -> usize {
        self.world
            .get_component::<BehaviorRuntimeSet>(self.entity)
            .map_or(0, |set| set.len())
    }
}

/// Loads `graph` the way an imported asset loads, and keeps it for the next brain or replacement.
fn load(load_graph: unsafe extern "C" fn(*const u8, i32) -> i32, graph: &[u8]) {
    // SAFETY: `graph` is readable for the length passed.
    let status = unsafe { load_graph(graph.as_ptr(), graph.len() as i32) };
    assert_eq!(status, 0, "the compiled graph asset must load");
}

/// Splits `quick:7` or `task:Hold:Cancelled:Running:7` into its shape and execution.
pub fn identity(event: &str) -> (&str, u64) {
    let (shape, id) = event.rsplit_once(':').expect("event carries an execution");
    (shape, id.parse().expect("execution is a number"))
}

pub fn shapes(events: &[String]) -> Vec<&str> {
    events
        .iter()
        .map(|event| match event.rsplit_once(':') {
            Some((shape, id)) if id.parse::<u64>().is_ok() => shape,
            _ => event.as_str(),
        })
        .collect()
}

pub fn execution_of(events: &[String], prefix: &str) -> u64 {
    let event = events
        .iter()
        .find(|event| event.starts_with(prefix))
        .unwrap_or_else(|| panic!("no {prefix} event in {events:?}"));
    identity(event).1
}
