use super::*;
use acacia_behavior::authoring::{
    BEHAVIOR_GRAPH_DOMAIN_VERSION, BehaviorGraphCompiler, BehaviorGraphDescriptorKeys as Keys, BehaviorGraphSchema,
    BehaviorTaskCatalog, BehaviorTaskManifestStatus, behavior_graph_domain,
};
use acacia_core::AssetId;
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphAssetValue, GraphCompileContext,
    GraphCompiler, GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphListValue, GraphNode, GraphSchema,
    GraphSchemaProvider, GraphTargetProfile, GraphValue, NodeId, PropertyDescriptor, descriptor,
};
use acacia_script_cs::ffi::world_ptr::enter_world;
use acacia_script_cs::hosting::managed_fn::ManagedFn;
use acacia_script_cs::systems::script_fixed_update;
use acacia_script_time::time::TimeSnapshot;

const BRAIN: &str = "ScriptTestAssembly.BehaviorLifecycleBrain";
const HELPER: &str = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
pub const DELTA: f32 = 0.016;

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

/// Resolves each asset a graph names to itself, as an import does for a project asset, whether or
/// not the runtime can load it.
struct ProjectAssets;

impl GraphAssetResolver for ProjectAssets {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Ok(asset)
    }
}

/// Builds a document from the kinds the schema declares, as the palette does. The task kinds come
/// from the manifest the real weaver wrote for this assembly.
pub struct Author {
    pub schema: GraphSchema,
    pub document: GraphDocument,
}

pub fn key(key: &str) -> DescriptorRef {
    descriptor(key).expect("a descriptor key")
}

pub fn text(value: &str) -> GraphValue {
    GraphValue::String(value.to_owned())
}

pub fn task_kind(task: &str) -> String {
    format!("{}{task}", Keys::TASK_KIND_PREFIX)
}

pub fn task_field(field: &str) -> String {
    format!("{}{field}", Keys::TASK_FIELD_PREFIX)
}

impl Author {
    pub fn new(assembly_dll: &Path) -> Self {
        let catalog = BehaviorTaskCatalog::load(&woven_metadata_dir(assembly_dll));
        assert_eq!(catalog.status(), &BehaviorTaskManifestStatus::Loaded);
        Self {
            schema: BehaviorGraphSchema::new(catalog).schema(),
            document: GraphDocument::new(GraphId::new(), behavior_graph_domain(), BEHAVIOR_GRAPH_DOMAIN_VERSION),
        }
    }

    pub fn add(&mut self, kind: &str, parent: Option<NodeId>) -> NodeId {
        let descriptor = self
            .schema
            .node_kind(&key(kind).key)
            .unwrap_or_else(|| panic!("the schema declares {kind}"));
        let parent = parent.map(|id| self.document.node(id).expect("the parent exists"));
        let node = descriptor
            .instantiate([0.0, 0.0], parent)
            .unwrap_or_else(|error| panic!("{kind} stands here: {error:?}"));
        let id = node.id;
        self.document.nodes.push(node);
        id
    }

    pub fn node_mut(&mut self, node: NodeId) -> &mut GraphNode {
        self.document
            .nodes
            .iter_mut()
            .find(|candidate| candidate.id == node)
            .expect("the node exists")
    }

    pub fn set(&mut self, node: NodeId, property: &str, value: GraphValue) {
        self.node_mut(node).properties.insert(key(property).key, value);
    }

    pub fn named(&mut self, kind: &str, parent: NodeId, name: &str) -> NodeId {
        let node = self.add(kind, Some(parent));
        self.set(node, Keys::PROPERTY_NAME, text(name));
        node
    }

    pub fn state_machine(&mut self, parallel: NodeId, order: i32, name: &str) -> NodeId {
        let run = self.add(Keys::NODE_RUN, Some(parallel));
        self.node_mut(run).order = Some(order);
        self.named(Keys::NODE_FSM, run, name)
    }

    /// A state whose body is one tree, which a transition may leave on an exit action.
    pub fn state(&mut self, fsm: NodeId, name: &str, tree: &str, exit: Option<&str>) -> (NodeId, NodeId) {
        let state = self.named(Keys::NODE_STATE, fsm, name);
        if let Some(exit) = exit {
            let list = GraphValue::List(GraphListValue {
                element_type: key(Keys::TYPE_STRING),
                values: vec![text(exit)],
            });
            self.set(state, Keys::PROPERTY_ON_EXIT, list);
        }
        let tree = self.named(Keys::NODE_BT, state, tree);
        (state, tree)
    }

    /// The state an FSM enters first.
    pub fn initial_state(&mut self, fsm: NodeId, name: &str, tree: &str, exit: Option<&str>) -> (NodeId, NodeId) {
        let (state, tree) = self.state(fsm, name, tree, exit);
        self.set(state, Keys::PROPERTY_INITIAL, GraphValue::Bool(true));
        (state, tree)
    }

    pub fn method_task(&mut self, parent: NodeId, leaf: &str) -> NodeId {
        let task = self.add(Keys::NODE_TASK, Some(parent));
        self.set(task, Keys::PROPERTY_LEAF, text(leaf));
        task
    }

    /// The property the schema declares on `kind` under `property`.
    pub fn property(&self, kind: &str, property: &str) -> &PropertyDescriptor {
        self.schema
            .node_kind(&key(kind).key)
            .unwrap_or_else(|| panic!("the schema declares {kind}"))
            .properties
            .iter()
            .find(|candidate| candidate.reference.key.as_str() == property)
            .unwrap_or_else(|| panic!("{kind} declares {property}"))
    }

    /// A transition from `from` to `to`, tried after the ones authored before it.
    pub fn transition(&mut self, from: NodeId, to: NodeId, property: &str, value: GraphValue) -> EdgeId {
        let port = |document: &GraphDocument, node: NodeId, port: &str| {
            document
                .node(node)
                .expect("the node exists")
                .ports
                .iter()
                .find(|candidate| candidate.definition.key.as_str() == port)
                .expect("the kind declares the port")
                .id
        };
        let id = EdgeId::new();
        let mut properties = self
            .schema
            .edge_kind(&key(Keys::EDGE_TRANSITION).key)
            .expect("the schema declares transitions")
            .default_properties();
        properties.insert(key(property).key, value);
        let edge = GraphEdge {
            id,
            kind: key(Keys::EDGE_TRANSITION),
            from: GraphEndpoint {
                node: from,
                port: Some(port(&self.document, from, Keys::PORT_STATE_OUT)),
            },
            to: GraphEndpoint {
                node: to,
                port: Some(port(&self.document, to, Keys::PORT_STATE_IN)),
            },
            order: None,
            properties,
            extensions: Default::default(),
        };
        self.document.edges.push(edge);
        id
    }

    /// The asset bytes an import of the document writes.
    pub fn compiled(&self) -> Vec<u8> {
        let target = GraphTargetProfile::default();
        let mut resolver = ProjectAssets;
        let mut context = GraphCompileContext::new(&target, &mut resolver);
        BehaviorGraphCompiler::new()
            .compile(&self.document, &mut context)
            .unwrap_or_else(|failure| panic!("the graph compiles: {:?}", failure.diagnostics))
            .bytes
    }
}

/// One state machine whose `initial` state runs `Quick`, then `Hold`, and calls `LeaveBusy` on exit.
pub fn lifecycle_graph(assembly_dll: &Path, initial: &str) -> Vec<u8> {
    let mut author = Author::new(assembly_dll);
    let root = author.add(Keys::NODE_ROOT, None);
    let machine = author.named(Keys::NODE_FSM, root, "M");
    let (_, body) = author.initial_state(machine, initial, "Body", Some("LeaveBusy"));
    let sequence = author.add(Keys::NODE_SEQUENCE, Some(body));
    let quick = author.method_task(sequence, "Quick");
    author.node_mut(quick).order = Some(0);
    let hold = author.method_task(sequence, "Hold");
    author.node_mut(hold).order = Some(1);
    author.compiled()
}

/// A root tree that runs the typed hold task with the label `typed`, its speed left to its declared
/// default, and its `Graph` field naming `dependency`, or nothing when it is nil.
pub fn typed_hold_graph(assembly_dll: &Path, dependency: AssetId) -> Vec<u8> {
    let mut author = Author::new(assembly_dll);
    let root = author.add(Keys::NODE_ROOT, None);
    let tree = author.named(Keys::NODE_BT, root, "Root");
    let hold = author.add(&task_kind("script-test.hold"), Some(tree));
    author.set(hold, &task_field("Label"), text("typed"));
    let graph = task_field("Graph");
    let Some(GraphValue::Asset(blank)) = &author.property(&task_kind("script-test.hold"), &graph).blank else {
        panic!("the hold's Graph field holds an asset");
    };
    let named = GraphAssetValue {
        asset: dependency,
        expected: blank.expected.clone(),
    };
    author.set(hold, &graph, GraphValue::Asset(named));
    author.compiled()
}

/// A gameplay machine and a body machine under one root `Parallel`. The gameplay machine's
/// `Attacking` runs the typed hold task labelled `regions`, and leaves when `AttackFinished` holds or
/// that task succeeds; the body pivots when `BodyPivot` holds. Returns the hold task's node.
pub fn author_regions(author: &mut Author) -> NodeId {
    let root = author.add(Keys::NODE_ROOT, None);
    let tree = author.named(Keys::NODE_BT, root, "Root");
    let parallel = author.add(Keys::NODE_PARALLEL, Some(tree));

    let gameplay = author.state_machine(parallel, 0, "Gameplay");
    let (grounded, grounded_tree) = author.initial_state(gameplay, "Grounded", "GroundedTree", None);
    author.method_task(grounded_tree, "GroundedWork");
    let (attacking, attacking_tree) = author.state(gameplay, "Attacking", "AttackingTree", Some("LeaveAttacking"));
    let hold = author.add(&task_kind("script-test.hold"), Some(attacking_tree));
    author.set(hold, &task_field("Label"), text("regions"));
    author.transition(grounded, attacking, Keys::PROPERTY_CONDITION, text("AttackPressed"));
    author.transition(attacking, grounded, Keys::PROPERTY_CONDITION, text("AttackFinished"));
    let success = GraphValue::Enum(key(Keys::STATUS_SUCCESS).key);
    author.transition(attacking, grounded, Keys::PROPERTY_ON_STATUS, success);

    let body = author.state_machine(parallel, 1, "Body");
    let (locomotion, locomotion_tree) = author.initial_state(body, "Locomotion", "LocomotionTree", None);
    author.method_task(locomotion_tree, "LocomotionWork");
    let (pivot, pivot_tree) = author.state(body, "Pivot", "PivotTree", Some("LeavePivot"));
    author.method_task(pivot_tree, "PivotWork");
    author.transition(locomotion, pivot, Keys::PROPERTY_CONDITION, text("BodyPivot"));
    hold
}

pub fn regions_graph(assembly_dll: &Path) -> Vec<u8> {
    let mut author = Author::new(assembly_dll);
    author_regions(&mut author);
    author.compiled()
}
