//! A graph authored from the editor's schema, compiled by its compiler and
//! loaded the way an imported asset loads, run by a real `AgentBrain`. The
//! project's task rows come from the manifest the real weaver wrote for this
//! assembly, and the engine's from the native task types the runtime registers.

use acacia_ecs::world::World;
use acacia_runtime::retain_managed_pinvoke_exports;
use acacia_script_cs::dispatch::ScriptDispatcher;
use acacia_script_cs::hosting::bridge::CoreClrHost;
use acacia_script_cs::hosting::runtime::CoreClrRuntime;
use acacia_script_cs::systems::script_update;
use acacia_script_cs::test_harness::{
    CoreClrTestHost, attach_script_field_blob as add_script_field_blob, attach_script_slot as add_script_slot,
    install_fixture_world, managed_script_type_id, register_script_type,
};
use acacia_script_fields::field_map::{FieldBlobEntry, FieldMapResource};
use acacia_scripting_build::script_test_assembly::{
    ScriptTestAssemblyPaths, build_script_test_assembly, emit_script_test_metadata,
};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use std::path::{Path, PathBuf};
use std::sync::{MutexGuard, OnceLock};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn staged_paths() -> &'static ScriptTestAssemblyPaths {
    static PATHS: OnceLock<ScriptTestAssemblyPaths> = OnceLock::new();
    PATHS.get_or_init(|| {
        retain_managed_pinvoke_exports();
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
    acacia_runtime::package_ffi::register();
    install_fixture_world(world, dispatcher);
}

#[path = "../../../acacia-behavior-ffi/tests/script_lifecycle/fixture.rs"]
pub mod fixture;
use acacia_behavior::authoring::{
    BEHAVIOR_GRAPH_DOMAIN_VERSION, BehaviorGraphCompiler, BehaviorGraphDescriptorKeys as Keys, BehaviorGraphSchema,
    BehaviorTaskCatalog, BehaviorTaskManifestStatus, behavior_graph_domain,
};
use acacia_behavior::engine::{NativeTask, NativeTaskContext, NativeTaskSet, NativeTaskType};
use acacia_behavior::script::BehaviorTaskField;
use acacia_behavior::{BehaviorRuntimeSet, LayerStatus};
use acacia_core::{AssetId, Entity};
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphAssetValue, GraphCompileContext,
    GraphCompiler, GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphListValue, GraphNode, GraphSchema,
    GraphSchemaProvider, GraphTargetProfile, GraphValue, NodeId, PropertyDescriptor, descriptor,
};
use acacia_scripting_core::FfiEntity;
use fixture::{Brain, execution_of, resolve, shapes};
use uuid::Uuid;

const HOLD: &str = "script-test.hold";
const AIM: &str = "acacia.test.aim";
const SET_FLOAT: &str = "acacia.animation3d.set-float";
const PLAY_MONTAGE: &str = "acacia.animation3d.play-montage";
const PLAY_SPRITE_CLIP: &str = "acacia.animation2d.play-sprite-clip";
const ATTACK_PRESSED: i32 = 1;
const FINISH: u64 = 99;
const QUEUED: i32 = 0;
const UPDATE_ENV: &str = "ACACIA_UPDATE_SERIALIZATION_FIXTURES";

/// What the `Target` of an [`Aim`] named on each tick, kept on the task's owner.
#[derive(Clone, Debug, Default, acacia_ecs::Component)]
#[component(clone = skip)]
struct Aims(Vec<Option<Entity>>);

/// A native task that notes the entity its target names.
struct Aim {
    target: u32,
}

impl NativeTask for Aim {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let aim = context.target(self.target);
        context
            .world()
            .write::<Aims>(context.owner(), move |aims| aims.0.push(aim));
        LayerStatus::Running
    }
}

/// The engine's animation tasks and [`Aim`].
fn native_task_types() -> Vec<NativeTaskType> {
    let aim = NativeTaskType::of_configured(
        AIM,
        &[BehaviorTaskField::identifier("Target", true, 0)],
        |reader| reader.identifier("Target"),
        |target| Aim { target: *target },
    );
    let mut task_types = acacia_behavior_animation::task_types(|_| true);
    task_types.push(aim.expect("the aim type declares"));
    task_types
}

/// A brain that runs `graph` in a world with the [`native_task_types`].
fn native_brain(runtime: &CoreClrRuntime, assembly_dll: &Path, graph: &[u8]) -> Brain {
    let mut brain = Brain::new(runtime, assembly_dll, graph);
    let mut set = NativeTaskSet::default();
    for task_type in native_task_types() {
        set.register(task_type).expect("each id is registered once");
    }
    brain.world.insert_resource(set);
    brain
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
/// from the manifest the real weaver wrote for this assembly and from the [`native_task_types`]. The
/// graph, its nodes and its edges are numbered in the order they are authored, so one document
/// compiles to the same bytes on every run.
struct Author {
    schema: GraphSchema,
    document: GraphDocument,
    numbered: u128,
}

fn key(key: &str) -> DescriptorRef {
    descriptor(key).expect("a descriptor key")
}

fn text(value: &str) -> GraphValue {
    GraphValue::String(value.to_owned())
}

fn task_kind(task: &str) -> String {
    format!("{}{task}", Keys::TASK_KIND_PREFIX)
}

fn task_field(field: &str) -> String {
    format!("{}{field}", Keys::TASK_FIELD_PREFIX)
}

impl Author {
    fn new(assembly_dll: &Path) -> Self {
        let catalog =
            BehaviorTaskCatalog::load(&woven_metadata_dir(assembly_dll)).with_native_tasks(&native_task_types());
        assert_eq!(catalog.status(), &BehaviorTaskManifestStatus::Loaded);
        let graph = GraphId::from_uuid(Uuid::from_u128(1));
        Self {
            schema: BehaviorGraphSchema::new(catalog).schema(),
            document: GraphDocument::new(graph, behavior_graph_domain(), BEHAVIOR_GRAPH_DOMAIN_VERSION),
            numbered: 1,
        }
    }

    fn next_id(&mut self) -> Uuid {
        self.numbered += 1;
        Uuid::from_u128(self.numbered)
    }

    fn add(&mut self, kind: &str, parent: Option<NodeId>) -> NodeId {
        let descriptor = self
            .schema
            .node_kind(&key(kind).key)
            .unwrap_or_else(|| panic!("the schema declares {kind}"));
        let parent = parent.map(|id| self.document.node(id).expect("the parent exists"));
        let mut node = descriptor
            .instantiate([0.0, 0.0], parent)
            .unwrap_or_else(|error| panic!("{kind} stands here: {error:?}"));
        node.id = NodeId::from_uuid(self.next_id());
        let id = node.id;
        self.document.nodes.push(node);
        id
    }

    fn node_mut(&mut self, node: NodeId) -> &mut GraphNode {
        self.document
            .nodes
            .iter_mut()
            .find(|candidate| candidate.id == node)
            .expect("the node exists")
    }

    fn set(&mut self, node: NodeId, property: &str, value: GraphValue) {
        self.node_mut(node).properties.insert(key(property).key, value);
    }

    fn named(&mut self, kind: &str, parent: NodeId, name: &str) -> NodeId {
        let node = self.add(kind, Some(parent));
        self.set(node, Keys::PROPERTY_NAME, text(name));
        node
    }

    fn state_machine(&mut self, parallel: NodeId, order: i32, name: &str) -> NodeId {
        let run = self.add(Keys::NODE_RUN, Some(parallel));
        self.node_mut(run).order = Some(order);
        self.named(Keys::NODE_FSM, run, name)
    }

    /// A state whose body is one tree, which a transition may leave on an exit action.
    fn state(&mut self, fsm: NodeId, name: &str, tree: &str, exit: Option<&str>) -> (NodeId, NodeId) {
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
    fn initial_state(&mut self, fsm: NodeId, name: &str, tree: &str, exit: Option<&str>) -> (NodeId, NodeId) {
        let (state, tree) = self.state(fsm, name, tree, exit);
        self.set(state, Keys::PROPERTY_INITIAL, GraphValue::Bool(true));
        (state, tree)
    }

    fn method_task(&mut self, parent: NodeId, leaf: &str) -> NodeId {
        let task = self.add(Keys::NODE_TASK, Some(parent));
        self.set(task, Keys::PROPERTY_LEAF, text(leaf));
        task
    }

    /// The property the schema declares on `kind` under `property`.
    fn property(&self, kind: &str, property: &str) -> &PropertyDescriptor {
        self.schema
            .node_kind(&key(kind).key)
            .unwrap_or_else(|| panic!("the schema declares {kind}"))
            .properties
            .iter()
            .find(|candidate| candidate.reference.key.as_str() == property)
            .unwrap_or_else(|| panic!("{kind} declares {property}"))
    }

    /// A transition from `from` to `to`, tried after the ones authored before it.
    fn transition(&mut self, from: NodeId, to: NodeId, property: &str, value: GraphValue) -> EdgeId {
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
        let id = EdgeId::from_uuid(self.next_id());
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
    fn compiled(&self) -> Vec<u8> {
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
fn lifecycle_graph(assembly_dll: &Path, initial: &str) -> Vec<u8> {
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
fn typed_hold_graph(assembly_dll: &Path, dependency: AssetId) -> Vec<u8> {
    let mut author = Author::new(assembly_dll);
    let root = author.add(Keys::NODE_ROOT, None);
    let tree = author.named(Keys::NODE_BT, root, "Root");
    let hold = author.add(&task_kind(HOLD), Some(tree));
    author.set(hold, &task_field("Label"), text("typed"));
    let graph = task_field("Graph");
    let Some(GraphValue::Asset(blank)) = &author.property(&task_kind(HOLD), &graph).blank else {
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
fn author_regions(author: &mut Author) -> NodeId {
    let root = author.add(Keys::NODE_ROOT, None);
    let tree = author.named(Keys::NODE_BT, root, "Root");
    let parallel = author.add(Keys::NODE_PARALLEL, Some(tree));

    let gameplay = author.state_machine(parallel, 0, "Gameplay");
    let (grounded, grounded_tree) = author.initial_state(gameplay, "Grounded", "GroundedTree", None);
    author.method_task(grounded_tree, "GroundedWork");
    let (attacking, attacking_tree) = author.state(gameplay, "Attacking", "AttackingTree", Some("LeaveAttacking"));
    let hold = author.add(&task_kind(HOLD), Some(attacking_tree));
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

fn regions_graph(assembly_dll: &Path) -> Vec<u8> {
    let mut author = Author::new(assembly_dll);
    author_regions(&mut author);
    author.compiled()
}

/// The `acacia-behavior-ffi` lifecycle tests run checked-in graph assets, since that crate reaches
/// neither the editor schema nor its compiler. Each is authored here again and compiled as an import
/// compiles it, so a change to the schema, the compiler or the woven tasks fails until the files are
/// rewritten with `ACACIA_UPDATE_SERIALIZATION_FIXTURES=1`.
#[test]
fn the_lifecycle_fixture_graphs_are_what_their_documents_compile_to() {
    let (assembly_dll, _) = build_and_get_paths();
    let unloaded = AssetId::from_stable_name("test://behavior-lifecycle/unloaded-graph");
    let graphs = [
        (
            "lifecycle.aval",
            fixture::LIFECYCLE_GRAPH,
            lifecycle_graph(&assembly_dll, "Busy"),
        ),
        (
            "replacement.aval",
            fixture::REPLACEMENT_GRAPH,
            lifecycle_graph(&assembly_dll, "Replacement"),
        ),
        (
            "typed_hold.aval",
            fixture::TYPED_HOLD_GRAPH,
            typed_hold_graph(&assembly_dll, AssetId::NIL),
        ),
        (
            "unresolved_hold.aval",
            fixture::UNRESOLVED_HOLD_GRAPH,
            typed_hold_graph(&assembly_dll, unloaded),
        ),
        ("regions.aval", fixture::REGIONS_GRAPH, regions_graph(&assembly_dll)),
    ];
    let folder = workspace_root().join("crates/acacia-behavior-ffi/tests/script_lifecycle/graphs");
    if std::env::var(UPDATE_ENV).as_deref() == Ok("1") {
        std::fs::create_dir_all(&folder).unwrap();
        for (file, _, authored) in &graphs {
            std::fs::write(folder.join(file), authored).unwrap();
        }
        return;
    }
    for (file, checked_in, authored) in &graphs {
        assert!(
            checked_in == authored,
            "{} is not what its document compiles to; rewrite it with {UPDATE_ENV}=1",
            folder.join(file).display()
        );
    }
}

#[test]
fn agent_brain_runs_a_graph_authored_from_the_editor_schema() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    // SAFETY: the probe is an `[UnmanagedCallersOnly]` method with exactly this signature, and
    // the shared runtime stays loaded.
    let set_conditions: extern "C" fn(i32) = unsafe { resolve(runtime, &assembly_dll, "SetBehaviorRegionConditions") };
    let mut author = Author::new(&assembly_dll);
    let hold = author_regions(&mut author);
    author.set(hold, &task_field("Speed"), GraphValue::F64(3.0));

    let mut brain = Brain::new(runtime, &assembly_dll, &author.compiled());
    assert!(brain.update().is_empty());
    assert_eq!(shapes(&brain.update()), ["grounded", "locomotion"]);

    set_conditions(ATTACK_PRESSED);
    let attacked = brain.update();
    set_conditions(0);
    assert_eq!(
        shapes(&attacked),
        ["grounded", "task:GroundedWork:Preempted:Running", "locomotion"]
    );

    // The authored config reaches the task, in place of its declared default.
    let attacking = brain.update();
    assert_eq!(shapes(&attacking), ["enter:regions:3", "tick:1", "locomotion"]);

    // The authored status transition leaves, and the body stays put.
    assert_eq!(brain.post(execution_of(&attacking, "tick:1"), FINISH), QUEUED);
    let finished = brain.update();
    assert_eq!(
        shapes(&finished),
        [
            "hook:7:99",
            "feedback:7:99",
            "tick:2",
            "exit:Completed",
            "task:script-test.hold:Completed:Success",
            "leave:Attacking",
            "locomotion"
        ]
    );
    assert_eq!(
        execution_of(&finished, "locomotion"),
        execution_of(&attacking, "locomotion")
    );
    assert_eq!(shapes(&brain.update()), ["grounded", "locomotion"]);
}

#[test]
fn agent_brain_refuses_an_authored_task_nothing_declares() {
    const MISSING_TASK_TYPE: i32 = 1;

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    // SAFETY: the probe is an `[UnmanagedCallersOnly]` method with exactly this signature, and
    // the shared runtime stays loaded.
    let assign: extern "C" fn(u64) -> i32 = unsafe { resolve(runtime, &assembly_dll, "AssignAuthoredBehaviorGraph") };
    let mut author = Author::new(&assembly_dll);
    let hold = author_regions(&mut author);
    // A task the build no longer declares: the import has no manifest to check
    // it by, so the document still compiles, and the brain is what refuses it.
    author.node_mut(hold).kind = key(&task_kind("script-test.retired"));

    let mut brain = Brain::new(runtime, &assembly_dll, &author.compiled());
    assert_eq!(brain.within_world(|brain| assign(brain.gc_handle)), MISSING_TASK_TYPE);
    assert!(brain.update().is_empty(), "a graph that does not bind must not run");
    assert_eq!(brain.native_instances(), 0);
}

/// The expected asset type of a task's asset field, as the schema declares it.
fn expected_asset(property: &PropertyDescriptor) -> String {
    let Some(GraphValue::Asset(asset)) = &property.blank else {
        panic!("{:?} is no asset field", property.reference);
    };
    let expected = asset.expected.as_ref().expect("the field expects a type");
    expected.key.to_string()
}

#[test]
fn engine_animation_tasks_are_authored_beside_the_woven_ones() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let author = Author::new(&assembly_dll);
    assert!(author.schema.node_kind(&key(&task_kind(HOLD)).key).is_some());
    let property = |task: &str, field: &str| author.property(&task_kind(task), &task_field(field)).clone();

    let parameter = property(SET_FLOAT, "Parameter");
    let source = parameter.choice_source.expect("the parameter is sourced");
    assert_eq!(source.domain, "acacia.animation3d");
    assert_eq!(source.source, "parameters");
    assert_eq!(source.filter.as_deref(), Some("float"));
    assert_eq!(source.from, [key(&task_field("Graph")).key]);
    assert_eq!(
        expected_asset(&property(SET_FLOAT, "Graph")),
        "acacia.animation3d.animationgraph"
    );
    assert_eq!(
        expected_asset(&property(PLAY_MONTAGE, "Montage")),
        "acacia.animation3d.montage"
    );
    assert_eq!(
        expected_asset(&property(PLAY_SPRITE_CLIP, "Clip")),
        "acacia.animation2d.spriteanimationclip"
    );
}

/// The authored config reaches the native task through the asset's bytes: its target names nothing
/// bound, so the task fails, and the authored failure transition leaves for the next state.
#[test]
fn an_authored_animation_task_that_fails_takes_its_failure_transition() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let mut author = Author::new(&assembly_dll);
    let root = author.add(Keys::NODE_ROOT, None);
    let machine = author.named(Keys::NODE_FSM, root, "Main");
    let (driving, driving_tree) = author.initial_state(machine, "Driving", "DrivingTree", None);
    let set_float = author.add(&task_kind(SET_FLOAT), Some(driving_tree));
    author.set(set_float, &task_field("Target"), GraphValue::U64(7));
    author.set(set_float, &task_field("Parameter"), text("speed"));
    author.set(set_float, &task_field("Value"), GraphValue::F64(1.5));
    let (failed, failed_tree) = author.state(machine, "Failed", "FailedTree", None);
    author.method_task(failed_tree, "GroundedWork");
    let failure = GraphValue::Enum(key(Keys::STATUS_FAILURE).key);
    author.transition(driving, failed, Keys::PROPERTY_ON_STATUS, failure);

    let mut brain = native_brain(runtime, &assembly_dll, &author.compiled());
    let mut events = Vec::new();
    for _ in 0..4 {
        events.extend(brain.update());
    }
    let events = shapes(&events);
    let failed = events
        .iter()
        .position(|event| *event == "task:acacia.animation3d.set-float:Completed:Failure");
    let grounded = events.iter().position(|event| *event == "grounded");
    assert!(failed.is_some() && failed < grounded, "{events:?}");
}

/// A root tree that runs one [`Aim`] at target 7, the one the script exports bind.
fn aim_graph(assembly_dll: &Path) -> Vec<u8> {
    let mut author = Author::new(assembly_dll);
    let root = author.add(Keys::NODE_ROOT, None);
    let tree = author.named(Keys::NODE_BT, root, "Root");
    let aim = author.add(&task_kind(AIM), Some(tree));
    author.set(aim, &task_field("Target"), GraphValue::U64(7));
    author.compiled()
}

/// A script binds a target before its brain runs. The native task finds it, still finds it after the
/// graph is replaced, and finds nothing once the script unbinds it.
#[test]
fn a_target_a_script_binds_reaches_the_native_tasks() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    // SAFETY: both are `[UnmanagedCallersOnly]` methods with exactly these signatures, and the
    // shared runtime stays loaded.
    let (bind, unbind): (extern "C" fn(u64, u64) -> i32, extern "C" fn(u64) -> i32) = unsafe {
        (
            resolve(runtime, &assembly_dll, "BindBehaviorTarget"),
            resolve(runtime, &assembly_dll, "UnbindBehaviorTarget"),
        )
    };
    let graph = aim_graph(&assembly_dll);
    let mut brain = native_brain(runtime, &assembly_dll, &graph);
    let target = brain.world.spawn();
    brain.world.register_component::<Aims>("Aims");
    brain.world.add_component(brain.entity, Aims::default());
    let aims = |brain: &mut Brain| {
        brain.update();
        let mut aims = brain
            .world
            .get_component_mut::<Aims>(brain.entity)
            .expect("the owner keeps its aims");
        std::mem::take(&mut aims.0)
    };

    let bits = FfiEntity::from(target).0;
    assert_eq!(brain.within_world(|brain| bind(brain.gc_handle, bits)), 0);
    brain.update();
    aims(&mut brain);
    assert_eq!(aims(&mut brain), [Some(target)]);

    assert_eq!(brain.replace_graph(&graph), 0);
    assert_eq!(aims(&mut brain), [Some(target)]);

    assert_eq!(brain.within_world(|brain| unbind(brain.gc_handle)), 0);
    assert_eq!(aims(&mut brain), [None]);
}

#[test]
fn agent_brain_refuses_an_engine_task_its_world_does_not_register() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();

    let mut brain = Brain::new(runtime, &assembly_dll, &aim_graph(&assembly_dll));
    for _ in 0..2 {
        assert!(brain.update().is_empty(), "a graph that does not bind must not run");
    }
    assert_eq!(brain.native_instances(), 0);
}
