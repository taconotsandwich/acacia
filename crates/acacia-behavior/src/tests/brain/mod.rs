//! A Rust brain running graphs authored from the editor's schema and compiled
//! to the asset a project imports, read through the owner's asset seam.

mod hosted;

use acacia_core::{AssetId, AssetRef};
use acacia_graph::{GraphAssetValue, GraphValue};
use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
use acacia_loader::{AssetServer, MemoryProvider, TomlCatalog};
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{FixedUpdate, OnDestroy, OnDisable, OnEnable, ScriptCtx, Update, script, serializable};

use crate::authoring::BehaviorGraphDescriptorKeys as Keys;
use crate::graph::authoring::tests::{Author, choice, compile_with, field, load_current_manifest, text, text_list};
use crate::script::{
    AgentBrain, AgentBrainError, BehaviorGraph, BehaviorTask, BehaviorTaskContext, BlackboardKey, ExecutionId,
    ExecutionPhase, ExitCause, FeedbackEventArgs, FeedbackKind, FeedbackResult, GraphChangedEventArgs, LayerStatus,
    StateChangedEventArgs, TaskExitEventArgs, behavior_leaves, behavior_task_type,
};
use crate::typed_task::{BehaviorBindingProblem, BehaviorBindingProblemKind as Kind};

const MANIFEST: &str = r#"{
  "tasks": [{
    "id": "test.hold", "fullName": "Test.Hold", "name": "Hold",
    "category": null, "tooltip": null,
    "fields": [
      {"name": "graph", "kind": "assetRef",
       "assetType": "acacia.behavior.behaviorgraph", "required": false},
      {"name": "label", "kind": "string", "required": true},
      {"name": "mode", "kind": "choice", "enumType": "Test.Mode",
       "values": ["Calm", "Busy"], "required": false, "default": "Calm"},
      {"name": "speed", "kind": "float", "required": false, "default": 2.0}
    ]
  }],
  "leaves": []
}"#;

const HOLD: &str = "acacia.behavior.task.test.hold";

/// The outcome the test posts to end a hold.
const RELEASE: FeedbackKind = FeedbackKind::new(4);

const HOLDING: BlackboardKey<ExecutionId> = BlackboardKey::new("holding");
const LOG: BlackboardKey<Vec<String>> = BlackboardKey::new("log");

fn record(context: &mut BehaviorTaskContext<'_, '_>, entry: String) {
    let blackboard = context.blackboard_mut();
    match blackboard.get_mut(LOG) {
        Some(log) => log.push(entry),
        None => blackboard.set(LOG, vec![entry]),
    }
}

/// Every hold exit, kept in the world so it outlives the brain.
#[derive(Default)]
struct ExitLog(Vec<String>);

impl acacia_ecs::Resource for ExitLog {}

/// How a hold holds.
#[serializable]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Mode {
    #[default]
    Calm,
    Busy,
}

/// Holds until the outcome `RELEASE` arrives for its activation.
#[behavior_task_type("test.hold")]
#[derive(Clone, Debug)]
struct Hold {
    #[field]
    graph: AssetRef<BehaviorGraph>,
    #[field(required)]
    label: String,
    #[field(choice)]
    mode: Mode,
    #[field]
    speed: f32,
    released: Option<u64>,
}

impl Default for Hold {
    fn default() -> Self {
        Self {
            graph: AssetRef::nil(),
            label: String::new(),
            mode: Mode::Calm,
            speed: 2.0,
            released: None,
        }
    }
}

impl BehaviorTask for Hold {
    fn enter(&mut self, context: &mut BehaviorTaskContext<'_, '_>) {
        let execution = context.execution();
        context.blackboard_mut().set(HOLDING, execution);
        let graph = match self.graph == AssetRef::nil() {
            true => String::new(),
            false => format!(" after {}", self.graph.id()),
        };
        let entry = format!("hold enter {} {:?} {}{graph}", self.label, self.mode, self.speed);
        record(context, entry);
    }

    fn tick(&mut self, _context: &mut BehaviorTaskContext<'_, '_>) -> LayerStatus {
        match self.released {
            Some(_) => LayerStatus::Success,
            None => LayerStatus::Running,
        }
    }

    fn exit(&mut self, context: &mut BehaviorTaskContext<'_, '_>, cause: ExitCause) {
        let entry = format!("hold exit {cause:?} {:?}", self.released);
        if let Some(mut exits) = context.resource_mut::<ExitLog>() {
            exits.0.push(entry.clone());
        }
        record(context, entry);
    }

    fn feedback(&mut self, context: &mut BehaviorTaskContext<'_, '_>, kind: FeedbackKind, value: u64) {
        if kind == RELEASE {
            self.released = Some(value);
        }
        record(context, format!("hold feedback {} {value}", kind.value()));
    }
}

/// A guard's leaves: it patrols until it sees its target.
#[derive(Clone, Debug, Default)]
struct GuardLeaves {
    sees_target: bool,
    steps: u32,
    log: Vec<String>,
}

#[behavior_leaves(tasks(Hold))]
impl GuardLeaves {
    #[condition("SeesTarget")]
    fn sees_target(brain: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> bool {
        brain.leaves().sees_target
    }

    #[task("Walk")]
    fn walk(brain: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> LayerStatus {
        let just_entered = brain.leaf_just_entered();
        let leaves = brain.leaves_mut();
        leaves.steps += 1;
        leaves.log.push(format!("walk {} {just_entered}", leaves.steps));
        if leaves.steps.is_multiple_of(2) {
            LayerStatus::Success
        } else {
            LayerStatus::Running
        }
    }

    #[action("Announce")]
    fn announce(brain: &mut AgentBrain<Self>, cx: &mut ScriptCtx<'_>) {
        let owner = cx.entity();
        brain
            .leaves_mut()
            .log
            .push(format!("announce {}", owner == cx.entity()));
    }
}

fn changed(brain: &mut AgentBrain<GuardLeaves>, _: &mut ScriptCtx<'_>, args: &StateChangedEventArgs) {
    let entry = format!(
        "state {} {:?} -> {} forced {}",
        args.region(),
        args.from_state(),
        args.to_state(),
        args.was_forced()
    );
    brain.leaves_mut().log.push(entry);
}

fn exited(brain: &mut AgentBrain<GuardLeaves>, _: &mut ScriptCtx<'_>, args: &TaskExitEventArgs) {
    let entry = format!("exit {} {:?} {:?}", args.task(), args.status(), args.cause());
    brain.leaves_mut().log.push(entry);
}

fn replaced(brain: &mut AgentBrain<GuardLeaves>, _: &mut ScriptCtx<'_>, args: &GraphChangedEventArgs) {
    let entry = format!("graph replaced {}", args.previous_asset().is_some());
    brain.leaves_mut().log.push(entry);
}

fn fed(brain: &mut AgentBrain<GuardLeaves>, _: &mut ScriptCtx<'_>, args: &FeedbackEventArgs) {
    let entry = format!("feedback {} {}", args.kind().value(), args.value());
    brain.leaves_mut().log.push(entry);
}

/// A script that owns a brain and forwards its lifecycle to it.
#[script]
#[derive(Clone, Default)]
struct Guard {
    brain: AgentBrain<GuardLeaves>,
}

impl Update for Guard {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.brain.update(cx);
    }
}

impl FixedUpdate for Guard {
    fn fixed_update(&mut self, cx: &mut ScriptCtx) {
        self.brain.fixed_update(cx);
    }
}

impl OnEnable for Guard {
    fn on_enable(&mut self, cx: &mut ScriptCtx) {
        self.brain.on_enable(cx);
    }
}

impl OnDisable for Guard {
    fn on_disable(&mut self, cx: &mut ScriptCtx) {
        self.brain.on_disable(cx);
    }
}

impl OnDestroy for Guard {
    fn on_destroy(&mut self, cx: &mut ScriptCtx) {
        self.brain.on_destroy(cx);
    }
}

/// Leaves that answer none of the guard graph's.
#[derive(Clone, Debug, Default)]
struct StrangerLeaves;

#[behavior_leaves]
impl StrangerLeaves {
    #[condition("SeesTarget")]
    fn sees_target(_: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> bool {
        false
    }
}

#[script]
#[derive(Clone, Default)]
struct Stranger {
    brain: AgentBrain<StrangerLeaves>,
}

/// Leaves that bind every leaf of the guard graph, with a hold type whose
/// fields disagree with what the graph configures.
#[derive(Clone, Debug, Default)]
struct StrictLeaves;

#[behavior_leaves(tasks(StrictHold))]
impl StrictLeaves {
    #[condition("SeesTarget")]
    fn sees_target(_: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> bool {
        false
    }

    #[task("Walk")]
    fn walk(_: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> LayerStatus {
        LayerStatus::Running
    }

    #[action("Announce")]
    fn announce(_: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) {}
}

#[serializable]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum StrictMode {
    #[default]
    Calm,
}

#[behavior_task_type("test.hold")]
#[derive(Clone, Debug, Default)]
struct StrictHold {
    #[field(required)]
    graph: AssetRef<BehaviorGraph>,
    #[field(required)]
    label: i32,
    #[field(choice)]
    mode: StrictMode,
    #[field(required)]
    steady: bool,
}

impl BehaviorTask for StrictHold {
    fn tick(&mut self, _: &mut BehaviorTaskContext<'_, '_>) -> LayerStatus {
        LayerStatus::Running
    }
}

/// Leaves whose two task types share an identifier.
#[derive(Clone, Debug, Default)]
struct TwiceLeaves;

#[behavior_leaves(tasks(Hold, StrictHold))]
impl TwiceLeaves {}

#[script]
#[derive(Clone, Default)]
struct Strict {
    brain: AgentBrain<StrictLeaves>,
}

/// The guard graph: `Patrol` announces itself and runs a tree that walks,
/// then holds; seeing the target moves the guard to `Alert`. The hold is
/// labelled `label` and names `after` as its next graph.
fn guard_graph(label: Option<&str>, after: Option<AssetId>) -> Vec<u8> {
    let mut author = Author::with_catalog(load_current_manifest(MANIFEST));
    let root = author.root();
    let fsm = author.named(Keys::NODE_FSM, root, "Main");
    let patrol = author.initial_state(fsm, "Patrol");
    author.set(patrol, Keys::PROPERTY_ON_ENTER, text_list(&["Announce"]));
    let work = author.named(Keys::NODE_BT, patrol, "Work");
    let sequence = author.add(Keys::NODE_SEQUENCE, Some(work));
    let walk = author.leaf(Keys::NODE_TASK, sequence, "Walk");
    author.node_mut(walk).order = Some(0);
    let hold = author.add(HOLD, Some(sequence));
    author.node_mut(hold).order = Some(1);
    if let Some(label) = label {
        author.set(hold, &field("label"), text(label));
    }
    if let Some(asset) = after {
        let value = GraphValue::Asset(GraphAssetValue { asset, expected: None });
        author.set(hold, &field("graph"), value);
    }
    author.set(hold, &field("speed"), GraphValue::F64(3.5));
    author.set(
        hold,
        &field("mode"),
        choice(&format!("{}Test.Mode.Busy", Keys::TASK_ENUM_PREFIX)),
    );
    let alert = author.named(Keys::NODE_STATE, fsm, "Alert");
    let spotted = author.transition(patrol, alert);
    author.set_edge(spotted, Keys::PROPERTY_CONDITION, text("SeesTarget"));
    let (output, _) = compile_with(&author.document, &Vec::from_iter(after));
    output.expect("the guard graph compiles").bytes
}

/// An asset server that serves `graphs` as compiled behavior graph assets.
fn asset_server(graphs: &[(AssetId, Vec<u8>)]) -> AssetServer {
    let mut provider = MemoryProvider::new();
    let mut catalog =
        format!("schema = {TOML_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n");
    for (id, bytes) in graphs {
        provider.insert(*id, bytes.clone());
        catalog.push_str(&format!(
            "[[entries]]\nasset_id = \"{id}\"\ntype_name = \"acacia.behavior.behaviorgraph\"\ncontent_group = 1\n\
             offset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
             keys = [\"project://assets/{id}.acaciagraph\"]\n"
        ));
    }
    let mut server = AssetServer::new();
    server.add_provider(provider);
    server.add_catalog(TomlCatalog::from_toml(&catalog).expect("the fixture catalog parses"));
    server
}

/// A world whose asset server serves `graphs`.
fn harness_serving(graphs: &[(AssetId, Vec<u8>)]) -> ScriptHarness {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(asset_server(graphs));
    harness
}

/// The asset id every guard starts with, and the one it may switch to.
const FIRST: AssetId = AssetId::from_uuid(uuid::Uuid::from_u128(1));
const SECOND: AssetId = AssetId::from_uuid(uuid::Uuid::from_u128(2));

fn guard_with_graph() -> (ScriptHarness, acacia_core::Entity) {
    let graph = FIRST;
    let mut harness = harness_serving(&[
        (FIRST, guard_graph(Some("post"), None)),
        (SECOND, guard_graph(Some("gate"), None)),
    ]);
    let node = harness.spawn();
    harness.attach(node, Guard::default());
    harness.script::<Guard, _>(node, |guard, cx| {
        guard.brain.on_state_changed(changed);
        guard.brain.on_task_exit(exited);
        guard.brain.on_feedback(fed);
        guard.brain.on_graph_changed(replaced);
        guard
            .brain
            .set_graph(cx, AssetRef::new(graph), false)
            .expect("the guard binds its graph");
    });
    (harness, node)
}

fn take_log(harness: &mut ScriptHarness, node: acacia_core::Entity) -> Vec<String> {
    harness.script::<Guard, _>(node, |guard, _| std::mem::take(&mut guard.brain.leaves_mut().log))
}

fn take_task_log(harness: &mut ScriptHarness, node: acacia_core::Entity) -> Vec<String> {
    harness.script::<Guard, _>(node, |guard, _| {
        let log = guard.brain.scratch().get_or_default(LOG, Vec::new());
        guard.brain.scratch_mut().remove(LOG);
        log
    })
}

#[test]
fn a_rust_brain_runs_an_authored_graph_with_rust_leaves_tasks_and_feedback() {
    let (mut harness, node) = guard_with_graph();

    harness.update();
    assert_eq!(
        take_log(&mut harness, node),
        ["announce true", "state Main None -> Patrol forced false"]
    );
    harness.update();
    assert_eq!(take_log(&mut harness, node), ["walk 1 true"]);
    assert!(take_task_log(&mut harness, node).is_empty());

    harness.update();
    assert_eq!(
        take_log(&mut harness, node),
        ["walk 2 false", "exit Walk Success Completed"]
    );
    assert_eq!(take_task_log(&mut harness, node), ["hold enter post Busy 3.5"]);

    let posted = harness.script::<Guard, _>(node, |guard, _| {
        let holding = guard.brain.scratch().get(HOLDING).copied().expect("the hold is active");
        guard.brain.post_feedback(holding, RELEASE, 7)
    });
    assert_eq!(posted, FeedbackResult::Queued);
    harness.update();
    assert_eq!(
        take_log(&mut harness, node),
        ["feedback 4 7", "exit test.hold Success Completed"]
    );
    assert_eq!(
        take_task_log(&mut harness, node),
        ["hold feedback 4 7", "hold exit Completed Some(7)"]
    );

    harness.script::<Guard, _>(node, |guard, _| guard.brain.leaves_mut().sees_target = true);
    harness.update();
    assert_eq!(
        take_log(&mut harness, node),
        [
            "walk 3 true",
            "exit Walk Running Preempted",
            "state Main Some(\"Patrol\") -> Alert forced false"
        ]
    );
    let states = harness.script::<Guard, _>(node, |guard, _| {
        (
            guard.brain.current_state().map(str::to_string),
            guard.brain.previous_state().map(str::to_string),
        )
    });
    assert_eq!(states, (Some("Alert".to_string()), Some("Patrol".to_string())));
}

/// Runs the guard until its hold is active.
fn guard_holding() -> (ScriptHarness, acacia_core::Entity, ExecutionId) {
    let (mut harness, node) = guard_with_graph();
    for _ in 0..3 {
        harness.update();
    }
    take_log(&mut harness, node);
    take_task_log(&mut harness, node);
    let holding = harness.script::<Guard, _>(node, |guard, _| guard.brain.scratch().get(HOLDING).copied());
    (harness, node, holding.expect("the hold is active"))
}

#[test]
fn a_replacement_graph_ends_the_running_tasks_before_it_starts() {
    let (mut harness, node, _) = guard_holding();

    harness.script::<Guard, _>(node, |guard, cx| {
        guard
            .brain
            .set_graph(cx, AssetRef::new(SECOND), false)
            .expect("the guard binds the replacement")
    });
    assert!(take_log(&mut harness, node).is_empty());
    harness.update();

    assert_eq!(
        take_log(&mut harness, node),
        [
            "exit test.hold Running Replaced",
            "graph replaced true",
            "announce true",
            "state Main None -> Patrol forced false"
        ]
    );
    assert_eq!(take_task_log(&mut harness, node), ["hold exit Replaced None"]);
    let graph = harness.script::<Guard, _>(node, |guard, _| guard.brain.graph());
    assert_eq!(graph, AssetRef::new(SECOND));
    harness.update();
    harness.update();
    assert_eq!(take_task_log(&mut harness, node), ["hold enter gate Busy 3.5"]);
}

#[test]
fn feedback_for_an_ended_activation_is_refused() {
    let (mut harness, node, holding) = guard_holding();
    harness.script::<Guard, _>(node, |guard, _| guard.brain.post_feedback(holding, RELEASE, 1));
    harness.update();

    let refused = harness.script::<Guard, _>(node, |guard, _| guard.brain.post_feedback(holding, RELEASE, 2));
    assert_eq!(refused, FeedbackResult::StaleExecution);
}

#[test]
fn disabling_the_owner_stops_the_brain_and_enabling_it_starts_a_new_execution() {
    let (mut harness, node, _) = guard_holding();

    harness.script::<Guard, _>(node, |_, cx| cx.set_script_enabled(false));
    let phase = harness.script::<Guard, _>(node, |guard, _| guard.brain.phase());
    assert_eq!(phase, ExecutionPhase::Stopped);
    assert_eq!(take_log(&mut harness, node), ["exit test.hold Running Disabled"]);
    assert_eq!(take_task_log(&mut harness, node), ["hold exit Disabled None"]);

    harness.script::<Guard, _>(node, |_, cx| cx.set_script_enabled(true));
    harness.update();
    let phase = harness.script::<Guard, _>(node, |guard, _| guard.brain.phase());
    assert_eq!(phase, ExecutionPhase::Active);
    assert_eq!(
        take_log(&mut harness, node),
        ["announce true", "state Main None -> Patrol forced false"]
    );
    harness.update();
    assert_eq!(take_log(&mut harness, node), ["walk 3 true"]);
}

#[test]
fn destroying_the_owner_ends_every_activation() {
    let (mut harness, node, _) = guard_holding();
    harness.insert_resource(ExitLog::default());

    harness.destroy(node);

    let other = harness.spawn();
    let exits = harness.ctx(other, |cx| cx.resource::<ExitLog>().map(|log| log.0.clone()));
    assert_eq!(exits, Some(vec!["hold exit Disabled None".to_string()]));
}

/// The problems a refusal names, by kind, leaf and field, in leaf-name order.
fn problems(refused: Result<(), AgentBrainError>) -> Vec<(Kind, String, Option<String>)> {
    let Err(AgentBrainError::Contract(error)) = refused else {
        panic!("the graph must not bind: {refused:?}");
    };
    let mut found: Vec<_> = error
        .problems()
        .iter()
        .map(|problem: &BehaviorBindingProblem| (problem.kind, problem.leaf.clone(), problem.field.clone()))
        .collect();
    found.sort_by(|left, right| (&left.1, &left.2).cmp(&(&right.1, &right.2)));
    found
}

#[test]
fn a_graph_whose_leaves_the_brain_does_not_bind_is_refused_with_every_problem() {
    let graph = AssetId::new();
    let mut harness = harness_serving(&[(graph, guard_graph(Some("post"), None))]);
    let node = harness.spawn();
    harness.attach(node, Stranger::default());

    let refused = harness.script::<Stranger, _>(node, |stranger, cx| {
        stranger.brain.set_graph(cx, AssetRef::new(graph), false)
    });

    let Err(AgentBrainError::Contract(error)) = &refused else {
        panic!("the graph must not bind: {refused:?}");
    };
    assert_eq!(error.brain_type(), std::any::type_name::<StrangerLeaves>());
    assert_eq!(error.asset().required_leaves().len(), 4);
    let message = error.to_string();
    assert!(
        message.starts_with(&format!(
            "Behavior graph cannot bind to brain '{}'. ",
            error.brain_type()
        )),
        "{message}"
    );
    assert!(
        message.contains("Task type 'test.hold' is not registered."),
        "{message}"
    );
    assert_eq!(
        problems(refused),
        [
            (Kind::MissingLeaf, "Announce".to_string(), None),
            (Kind::MissingLeaf, "Walk".to_string(), None),
            (Kind::MissingTaskType, "test.hold".to_string(), None),
        ]
    );
}

#[test]
fn a_typed_task_missing_a_required_value_fails_the_binding() {
    let graph = AssetId::new();
    let mut harness = harness_serving(&[(graph, guard_graph(None, None))]);
    let node = harness.spawn();
    harness.attach(node, Guard::default());

    let refused = harness.script::<Guard, _>(node, |guard, cx| guard.brain.set_graph(cx, AssetRef::new(graph), false));

    assert_eq!(
        problems(refused),
        [(
            Kind::MissingRequiredValue,
            "test.hold".to_string(),
            Some("label".to_string())
        )]
    );
}

#[test]
fn a_typed_task_whose_values_disagree_with_its_fields_names_each_field() {
    let graph = AssetId::new();
    let mut harness = harness_serving(&[(graph, guard_graph(Some("post"), None))]);
    let node = harness.spawn();
    harness.attach(node, Strict::default());

    let refused = harness.script::<Strict, _>(node, |strict, cx| {
        strict.brain.set_graph(cx, AssetRef::new(graph), false)
    });

    let hold = |kind, field: &str| (kind, "test.hold".to_string(), Some(field.to_string()));
    assert_eq!(
        problems(refused),
        [
            hold(Kind::MissingRequiredValue, "graph"),
            hold(Kind::IncompatibleValue, "label"),
            hold(Kind::IncompatibleValue, "mode"),
            hold(Kind::UnknownField, "speed"),
            hold(Kind::MissingRequiredValue, "steady"),
        ]
    );
}

#[test]
fn a_typed_task_reads_the_asset_its_node_references() {
    let graph = AssetId::new();
    let mut harness = harness_serving(&[
        (graph, guard_graph(Some("post"), Some(SECOND))),
        (SECOND, guard_graph(Some("gate"), None)),
    ]);
    let node = harness.spawn();
    harness.attach(node, Guard::default());
    harness.script::<Guard, _>(node, |guard, cx| {
        guard
            .brain
            .set_graph(cx, AssetRef::new(graph), false)
            .expect("the referenced graph resolves")
    });

    for _ in 0..3 {
        harness.update();
    }

    assert_eq!(
        take_task_log(&mut harness, node),
        [format!("hold enter post Busy 3.5 after {SECOND}")]
    );
}

#[test]
fn a_typed_task_referencing_an_asset_of_another_type_fails_the_binding() {
    let graph = AssetId::new();
    let elsewhere = AssetId::new();
    let mut harness = harness_serving(&[(graph, guard_graph(Some("post"), Some(elsewhere)))]);
    let node = harness.spawn();
    harness.attach(node, Guard::default());

    let refused = harness.script::<Guard, _>(node, |guard, cx| guard.brain.set_graph(cx, AssetRef::new(graph), false));

    assert_eq!(
        problems(refused),
        [(
            Kind::UnresolvedAsset,
            "test.hold".to_string(),
            Some("graph".to_string())
        )]
    );
}

#[test]
fn two_task_types_of_one_identifier_are_refused() {
    let mut harness = harness_serving(&[(FIRST, guard_graph(Some("post"), None))]);
    let node = harness.spawn();
    let mut brain = AgentBrain::<TwiceLeaves>::default();

    let refused = harness.ctx(node, |cx| brain.set_graph(cx, AssetRef::new(FIRST), false));

    assert!(
        matches!(&refused, Err(AgentBrainError::DuplicateTaskType(id)) if id == "test.hold"),
        "{refused:?}"
    );
}

#[test]
fn the_time_a_leaf_covers_is_on_the_brains_clock_and_zero_outside_it() {
    let (mut harness, node) = guard_with_graph();
    harness.update();
    let outside = harness.script::<Guard, _>(node, |guard, _| guard.brain.delta_time());
    assert_eq!(outside, 0.0);
}

#[test]
fn a_brain_names_the_state_and_the_clock_it_refuses() {
    let (mut harness, node) = guard_with_graph();
    harness.update();
    harness.script::<Guard, _>(node, |guard, cx| {
        let forced = guard.brain.force_state(cx, "Nowhere");
        assert!(
            matches!(&forced, Err(AgentBrainError::UnknownState { state, .. }) if state == "Nowhere"),
            "{forced:?}"
        );
        let ticked = guard.brain.tick(cx, 0.1);
        assert!(
            matches!(
                ticked,
                Err(AgentBrainError::WrongClock {
                    owner: crate::BehaviorClock::Frame
                })
            ),
            "{ticked:?}"
        );
        let configured = guard
            .brain
            .configure_clock(crate::BehaviorClock::Manual, 2, crate::PausePolicy::Freeze);
        assert!(
            matches!(
                configured,
                Err(AgentBrainError::InvalidTickInterval { tick_interval: 2, .. })
            ),
            "{configured:?}"
        );
    });
}

#[test]
fn a_brain_without_a_graph_says_so() {
    let mut harness = harness_serving(&[]);
    let node = harness.spawn();
    harness.attach(node, Guard::default());

    let refused = harness.script::<Guard, _>(node, |guard, cx| guard.brain.ensure_initialized(cx));

    assert!(matches!(refused, Err(AgentBrainError::NoGraph)), "{refused:?}");
    let graph = harness.script::<Guard, _>(node, |guard, _| guard.brain.graph());
    assert_eq!(graph, AssetRef::<BehaviorGraph>::nil());
}
