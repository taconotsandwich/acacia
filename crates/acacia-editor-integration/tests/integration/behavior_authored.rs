//! A graph authored from the editor's schema, compiled by its compiler and
//! loaded the way an imported asset loads, run by a real `AgentBrain`. The task
//! rows come from the manifest the real weaver wrote for this assembly.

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
            emit_script_test_metadata(
                &workspace_root(),
                staged_paths(),
                "aggregate-lifecycle-field-map",
                true,
            )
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
use acacia_behavior::BehaviorRuntimeSet;
use acacia_behavior::authoring::{
    BEHAVIOR_GRAPH_DOMAIN_VERSION, BehaviorGraphCompiler, BehaviorGraphDescriptorKeys as Keys, BehaviorGraphSchema,
    BehaviorTaskCatalog, BehaviorTaskManifestStatus, behavior_graph_domain,
};
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext, GraphCompiler,
    GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphListValue, GraphNode, GraphSchema, GraphSchemaProvider,
    GraphTargetProfile, GraphValue, NodeId, PropertyDescriptor, descriptor,
};
use fixture::{Brain, execution_of, resolve, shapes};

const HOLD: &str = "script-test.hold";
const REPORT_FAILURE: &str = "script-test.report-failure";
const SET_FLOAT: &str = "acacia.animation3d.set-float";
const PLAY_MONTAGE: &str = "acacia.animation3d.play-montage";
const PLAY_SPRITE_CLIP: &str = "acacia.animation2d.play-sprite-clip";
const ATTACK_PRESSED: i32 = 1;
const FINISH: u64 = 99;
const QUEUED: i32 = 0;

struct NoAssets;

impl GraphAssetResolver for NoAssets {
    fn resolve(
        &mut self,
        asset: acacia_core::AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<acacia_core::AssetId, GraphAssetResolveError> {
        Err(GraphAssetResolveError::Unresolved {
            asset,
            message: "this graph names no asset".to_owned(),
        })
    }
}

/// Builds a document from the kinds the schema declares, as the palette does.
struct Author {
    schema: GraphSchema,
    document: GraphDocument,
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

impl Author {
    fn new(assembly_dll: &Path) -> Self {
        let catalog = BehaviorTaskCatalog::load(&woven_metadata_dir(assembly_dll));
        assert_eq!(catalog.status(), &BehaviorTaskManifestStatus::Loaded);
        Self {
            schema: BehaviorGraphSchema::new(catalog).schema(),
            document: GraphDocument::new(GraphId::new(), behavior_graph_domain(), BEHAVIOR_GRAPH_DOMAIN_VERSION),
        }
    }

    fn add(&mut self, kind: &str, parent: Option<NodeId>) -> NodeId {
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

    fn method_task(&mut self, tree: NodeId, leaf: &str) {
        let task = self.add(Keys::NODE_TASK, Some(tree));
        self.set(task, Keys::PROPERTY_LEAF, text(leaf));
    }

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
}

/// A gameplay machine and a body machine under one root `Parallel`. The gameplay
/// machine's `Attacking` runs a typed task with one authored value, and leaves
/// when that task succeeds. Returns the task's node.
fn author_regions(author: &mut Author) -> NodeId {
    let root = author.add(Keys::NODE_ROOT, None);
    let tree = author.named(Keys::NODE_BT, root, "Root");
    let parallel = author.add(Keys::NODE_PARALLEL, Some(tree));

    let gameplay = author.state_machine(parallel, 0, "Gameplay");
    let (grounded, grounded_tree) = author.state(gameplay, "Grounded", "GroundedTree", None);
    author.set(grounded, Keys::PROPERTY_INITIAL, GraphValue::Bool(true));
    author.method_task(grounded_tree, "GroundedWork");
    let (attacking, attacking_tree) = author.state(gameplay, "Attacking", "AttackingTree", Some("LeaveAttacking"));
    let hold = author.add(&task_kind(HOLD), Some(attacking_tree));
    let field = |name: &str| format!("{}{name}", Keys::TASK_FIELD_PREFIX);
    author.set(hold, &field("Label"), text("regions"));
    author.set(hold, &field("Speed"), GraphValue::F64(3.0));
    author.transition(grounded, attacking, Keys::PROPERTY_CONDITION, text("AttackPressed"));
    let success = GraphValue::Enum(key(Keys::STATUS_SUCCESS).key);
    author.transition(attacking, grounded, Keys::PROPERTY_ON_STATUS, success);

    let body = author.state_machine(parallel, 1, "Body");
    let (locomotion, locomotion_tree) = author.state(body, "Locomotion", "LocomotionTree", None);
    author.set(locomotion, Keys::PROPERTY_INITIAL, GraphValue::Bool(true));
    author.method_task(locomotion_tree, "LocomotionWork");
    hold
}

/// The asset bytes an import of `document` would write.
fn compiled(document: &GraphDocument) -> Vec<u8> {
    let target = GraphTargetProfile::default();
    let mut resolver = NoAssets;
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    BehaviorGraphCompiler::new()
        .compile(document, &mut context)
        .unwrap_or_else(|failure| panic!("the graph compiles: {:?}", failure.diagnostics))
        .bytes
}

fn load_for_the_next_brain(runtime: &CoreClrRuntime, assembly_dll: &Path, payload: &[u8]) {
    // SAFETY: the probe is an `[UnmanagedCallersOnly]` method with exactly this signature, and
    // the shared runtime stays loaded.
    let load: unsafe extern "C" fn(*const u8, i32) -> i32 =
        unsafe { resolve(runtime, assembly_dll, "CacheAuthoredBehaviorGraph") };
    // SAFETY: `payload` is readable for the length passed.
    assert_eq!(unsafe { load(payload.as_ptr(), payload.len() as i32) }, 0);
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
    author_regions(&mut author);
    load_for_the_next_brain(runtime, &assembly_dll, &compiled(&author.document));

    let mut brain = Brain::created_by(runtime, &assembly_dll, "CreateAuthoredBehaviorBrain");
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
    load_for_the_next_brain(runtime, &assembly_dll, &compiled(&author.document));

    let mut brain = Brain::created_by(runtime, &assembly_dll, "CreateBehaviorUnboundTaskBrain");
    assert_eq!(brain.within_world(|brain| assign(brain.gc_handle)), 1);
    assert!(brain.update().is_empty(), "a graph that does not bind must not run");
    assert_eq!(brain.native_instances(), 0);
}

/// The expected asset type of a task's asset field, as the woven manifest gave it to the schema.
fn expected_asset(property: &PropertyDescriptor) -> String {
    let Some(GraphValue::Asset(asset)) = &property.blank else {
        panic!("{:?} is no asset field", property.reference);
    };
    let expected = asset.expected.as_ref().expect("the field expects a type");
    expected.key.to_string()
}

#[test]
fn engine_animation_tasks_declare_their_bindings_through_the_woven_manifest() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let author = Author::new(&assembly_dll);
    let property = |task: &str, field: &str| {
        let kind = author
            .schema
            .node_kind(&key(&task_kind(task)).key)
            .unwrap_or_else(|| panic!("the manifest declares {task}"));
        let field = format!("{}{field}", Keys::TASK_FIELD_PREFIX);
        kind.properties
            .iter()
            .find(|property| property.reference.key.as_str() == field)
            .unwrap_or_else(|| panic!("{task} declares {field}"))
            .clone()
    };

    let parameter = property(SET_FLOAT, "Parameter");
    let source = parameter.choice_source.expect("the parameter is sourced");
    assert_eq!(source.domain, "acacia.animation3d");
    assert_eq!(source.source, "parameters");
    assert_eq!(source.filter.as_deref(), Some("float"));
    assert_eq!(source.from, [key(&format!("{}Graph", Keys::TASK_FIELD_PREFIX)).key]);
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

/// The authored config reaches the real task through its manifest and bytes: its
/// target names nothing bound, so the task fails with that number, and the
/// authored failure transition leaves for a state that reads why.
#[test]
fn an_authored_animation_task_that_fails_takes_its_failure_transition() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let mut author = Author::new(&assembly_dll);
    let root = author.add(Keys::NODE_ROOT, None);
    let machine = author.named(Keys::NODE_FSM, root, "Main");
    let (driving, driving_tree) = author.state(machine, "Driving", "DrivingTree", None);
    author.set(driving, Keys::PROPERTY_INITIAL, GraphValue::Bool(true));
    let set_float = author.add(&task_kind(SET_FLOAT), Some(driving_tree));
    let field = |name: &str| format!("{}{name}", Keys::TASK_FIELD_PREFIX);
    author.set(set_float, &field("Target"), GraphValue::U64(7));
    author.set(set_float, &field("Parameter"), text("speed"));
    author.set(set_float, &field("Value"), GraphValue::F64(1.5));
    let (failed, failed_tree) = author.state(machine, "Failed", "FailedTree", None);
    author.add(&task_kind(REPORT_FAILURE), Some(failed_tree));
    let failure = GraphValue::Enum(key(Keys::STATUS_FAILURE).key);
    author.transition(driving, failed, Keys::PROPERTY_ON_STATUS, failure);
    load_for_the_next_brain(runtime, &assembly_dll, &compiled(&author.document));

    let mut brain = Brain::created_by(runtime, &assembly_dll, "CreateAuthoredBehaviorBrain");
    let mut events = Vec::new();
    for _ in 0..4 {
        events.extend(brain.update());
    }
    let events = shapes(&events);
    assert!(
        events.contains(&"task:acacia.animation3d.set-float:Completed:Failure"),
        "{events:?}"
    );
    assert!(
        events.contains(&"reported:Animator target 7 is not bound."),
        "{events:?}"
    );
}
