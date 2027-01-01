//! Instruction counts for what a game pays a crowd of agents for, each a
//! node with a Rust script that holds an `AgentBrain` and forwards its
//! callbacks to it. A frame is the script host's own update pass, so it
//! holds the pass over the scripts, the brains and the leaves they answer.
//! A C# brain runs the same VM behind the C ABI.
//!
//! The counts are the same on any number of cores: the update pass runs on
//! the thread that drives it. [`assert_one_thread`] fails a case that started
//! another.

use acacia_behavior::authoring::{
    BEHAVIOR_GRAPH_DOMAIN_VERSION, BehaviorGraphCompiler, BehaviorGraphDescriptorKeys as Keys, BehaviorGraphSchema,
    BehaviorTaskCatalog, behavior_graph_domain,
};
use acacia_behavior::script::{AgentBrain, BlackboardKey, LayerStatus, behavior_leaves};
use acacia_benchmark_support::{Instructions, criterion_case, criterion_parameterized_cases};
use acacia_core::{AssetId, AssetRef, Entity};
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext, GraphCompiler,
    GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphListValue, GraphSchema, GraphSchemaProvider,
    GraphTargetProfile, GraphValue, NodeId, descriptor,
};
use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
use acacia_loader::{AssetServer, MemoryProvider, TomlCatalog};
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{ScriptCtx, Start, Update, script};
use criterion::{Criterion, criterion_main};
use uuid::Uuid;

/// Frames a case counts. Several, so that the agents whose task happens to
/// end in a frame do not decide the count.
const FRAMES: u32 = 10;
/// Frames the agents live before a case, a second of play.
const LIVED: u32 = 60;
const GRAPH: AssetId = AssetId::from_uuid(Uuid::from_u128(1));
/// Never, for something an agent does every so many ticks.
const NEVER: u32 = u32::MAX;

const POSITION: BlackboardKey<[f32; 3]> = BlackboardKey::new("position");
const TARGET: BlackboardKey<u64> = BlackboardKey::new("target");
const HEALTH: BlackboardKey<f32> = BlackboardKey::new("health");
const VISITS: BlackboardKey<u32> = BlackboardKey::new("visits");

/// What an agent knows, does and has done.
#[derive(Clone, Debug, Default)]
struct Agent {
    /// Ticks a walk to the next point takes.
    walk_ticks: u32,
    /// Every how many looks it finds or loses its target.
    look_period: u32,
    /// Whether it keeps notes on its blackboard as it walks.
    takes_notes: bool,
    walked: u32,
    looks: u32,
    walks_ended: u32,
    states_entered: u32,
}

impl Agent {
    /// Walks of four to eight ticks, and a target found or lost every 16 to
    /// 31 looks: in a frame a few of the agents pick a new point and fewer
    /// change their state, not all of them at once.
    fn usual(index: u32) -> Self {
        Self {
            walk_ticks: 4 + index % 5,
            look_period: 16 + index % 16,
            ..Self::default()
        }
    }

    /// Walk on without an end, in the state it is in.
    fn walk_on(&mut self) {
        self.walk_ticks = NEVER;
        self.look_period = NEVER;
    }

    fn look(&mut self) -> bool {
        self.looks += 1;
        self.looks.is_multiple_of(self.look_period)
    }
}

#[behavior_leaves]
impl Agent {
    #[action("Entered")]
    fn entered(brain: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) {
        brain.leaves_mut().states_entered += 1;
    }

    #[condition("SeesTarget")]
    fn sees_target(brain: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> bool {
        brain.leaves_mut().look()
    }

    #[condition("LostTarget")]
    fn lost_target(brain: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> bool {
        brain.leaves_mut().look()
    }

    #[condition("IsHurt")]
    fn is_hurt(_: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> bool {
        false
    }

    #[condition("InReach")]
    fn in_reach(_: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> bool {
        true
    }

    #[task("Heal")]
    fn heal(_: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> LayerStatus {
        LayerStatus::Success
    }

    #[task("PickPoint")]
    fn pick_point(_: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> LayerStatus {
        LayerStatus::Success
    }

    #[task("Strike")]
    fn strike(_: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> LayerStatus {
        LayerStatus::Success
    }

    #[task("Walk")]
    fn walk(brain: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> LayerStatus {
        if brain.leaves().takes_notes {
            take_notes(brain);
        }
        let agent = brain.leaves_mut();
        agent.walked += 1;
        if agent.walked.is_multiple_of(agent.walk_ticks) {
            agent.walks_ended += 1;
            LayerStatus::Success
        } else {
            LayerStatus::Running
        }
    }
}

/// Read four entries of the blackboard and write them again.
fn take_notes(brain: &mut AgentBrain<Agent>) {
    let board = brain.scratch();
    let [x, y, z] = board.get_or_default(POSITION, [0.0; 3]);
    let target = board.get_or_default(TARGET, 0);
    let health = board.get_or_default(HEALTH, 100.0);
    let visits = board.get_or_default(VISITS, 0);
    let board = brain.scratch_mut();
    board.set(POSITION, [x + 0.1, y, z]);
    board.set(TARGET, target ^ 1);
    board.set(HEALTH, health - 0.01);
    board.set(VISITS, visits + 1);
}

/// The script of an agent's node.
#[script]
#[derive(Clone, Default)]
struct Guard {
    brain: AgentBrain<Agent>,
}

impl Start for Guard {
    fn start(&mut self, cx: &mut ScriptCtx) {
        self.brain
            .set_graph(cx, AssetRef::new(GRAPH), false)
            .expect("the brain binds the graph");
    }
}

impl Update for Guard {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.brain.update(cx);
    }
}

/// Builds a graph from the schema's own kinds, as the editor does, with ids
/// that are the same in every run.
struct Author {
    schema: GraphSchema,
    document: GraphDocument,
    ids: u128,
}

fn key(key: &str) -> DescriptorRef {
    descriptor(key).expect("the behavior graph's keys are valid")
}

fn text(value: &str) -> GraphValue {
    GraphValue::String(value.to_string())
}

impl Author {
    fn new() -> Self {
        let graph = GraphId::from_uuid(Uuid::from_u128(1));
        Self {
            schema: BehaviorGraphSchema::new(BehaviorTaskCatalog::absent()).schema(),
            document: GraphDocument::new(graph, behavior_graph_domain(), BEHAVIOR_GRAPH_DOMAIN_VERSION),
            ids: 1,
        }
    }

    fn id(&mut self) -> Uuid {
        self.ids += 1;
        Uuid::from_u128(self.ids)
    }

    /// Add a `kind` below `parent`, after the children it already has.
    fn add(&mut self, kind: &str, parent: Option<NodeId>) -> NodeId {
        let id = NodeId::from_uuid(self.id());
        let siblings = self.document.nodes.iter().filter(|node| node.parent == parent).count();
        let parent = parent.map(|id| self.document.node(id).expect("the parent exists"));
        let kind = self
            .schema
            .node_kind(&key(kind).key)
            .expect("the schema declares the kind");
        let mut node = kind
            .instantiate([0.0, 0.0], parent)
            .expect("the kind stands below its parent");
        node.id = id;
        node.order = Some(siblings as i32);
        self.document.nodes.push(node);
        id
    }

    fn set(&mut self, node: NodeId, property: &str, value: GraphValue) {
        let node = self.document.nodes.iter_mut().find(|candidate| candidate.id == node);
        node.expect("the node exists")
            .properties
            .insert(key(property).key, value);
    }

    fn named(&mut self, kind: &str, parent: NodeId, name: &str) -> NodeId {
        let node = self.add(kind, Some(parent));
        self.set(node, Keys::PROPERTY_NAME, text(name));
        node
    }

    /// A state that runs a tree, and the tree's root.
    fn state(&mut self, machine: NodeId, name: &str) -> (NodeId, NodeId) {
        let state = self.named(Keys::NODE_STATE, machine, name);
        let entered = GraphValue::List(GraphListValue {
            element_type: key(Keys::TYPE_STRING),
            values: vec![text("Entered")],
        });
        self.set(state, Keys::PROPERTY_ON_ENTER, entered);
        let tree = self.named(Keys::NODE_BT, state, &format!("{name}Tree"));
        (state, tree)
    }

    fn leaf(&mut self, kind: &str, parent: NodeId, leaf: &str) {
        let node = self.add(kind, Some(parent));
        self.set(node, Keys::PROPERTY_LEAF, text(leaf));
    }

    fn transition(&mut self, from: NodeId, to: NodeId, condition: &str) {
        let port = |node: NodeId, port: &str| {
            let ports = &self.document.node(node).expect("the state exists").ports;
            let port = ports.iter().find(|candidate| candidate.definition.key.as_str() == port);
            Some(port.expect("a state has the port").id)
        };
        let from = GraphEndpoint {
            node: from,
            port: port(from, Keys::PORT_STATE_OUT),
        };
        let to = GraphEndpoint {
            node: to,
            port: port(to, Keys::PORT_STATE_IN),
        };
        let kind = key(Keys::EDGE_TRANSITION);
        let transitions = self
            .schema
            .edge_kind(&kind.key)
            .expect("the schema declares transitions");
        let mut properties = transitions.default_properties();
        properties.insert(key(Keys::PROPERTY_CONDITION).key, text(condition));
        let id = EdgeId::from_uuid(self.id());
        self.document.edges.push(GraphEdge {
            id,
            kind,
            from,
            to,
            order: None,
            properties,
            extensions: Default::default(),
        });
    }
}

/// The graph names no asset.
struct NoAssets;

impl GraphAssetResolver for NoAssets {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Err(GraphAssetResolveError::Unresolved {
            asset,
            message: "the graph names no asset".to_string(),
        })
    }
}

/// A guard: `Patrol` heals when hurt and otherwise walks from point to
/// point, `Chase` follows its target and strikes. It moves between the two
/// as it finds and loses its target.
fn guard_graph() -> Vec<u8> {
    let mut author = Author::new();
    let root = author.add(Keys::NODE_ROOT, None);
    let machine = author.named(Keys::NODE_FSM, root, "Main");

    let (patrol, tree) = author.state(machine, "Patrol");
    author.set(patrol, Keys::PROPERTY_INITIAL, GraphValue::Bool(true));
    let choice = author.add(Keys::NODE_SELECTOR, Some(tree));
    let recover = author.add(Keys::NODE_SEQUENCE, Some(choice));
    author.leaf(Keys::NODE_CONDITION, recover, "IsHurt");
    author.leaf(Keys::NODE_TASK, recover, "Heal");
    let walk = author.add(Keys::NODE_SEQUENCE, Some(choice));
    author.leaf(Keys::NODE_TASK, walk, "PickPoint");
    author.leaf(Keys::NODE_TASK, walk, "Walk");

    let (chase, tree) = author.state(machine, "Chase");
    let attack = author.add(Keys::NODE_SEQUENCE, Some(tree));
    author.leaf(Keys::NODE_CONDITION, attack, "InReach");
    author.leaf(Keys::NODE_TASK, attack, "Strike");
    author.leaf(Keys::NODE_TASK, attack, "Walk");

    author.transition(patrol, chase, "SeesTarget");
    author.transition(chase, patrol, "LostTarget");

    let target = GraphTargetProfile::default();
    let mut resolver = NoAssets;
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    let output = BehaviorGraphCompiler::new().compile(&author.document, &mut context);
    output.expect("the guard graph compiles").bytes
}

/// Agents whose scripts have not started, and an asset server that serves
/// their graph.
fn attached(count: usize) -> (ScriptHarness, Vec<Entity>) {
    let mut provider = MemoryProvider::new();
    provider.insert(GRAPH, guard_graph());
    let catalog = format!(
        "schema = {TOML_CATALOG_SCHEMA}\n\
         [[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
         [[entries]]\nasset_id = \"{GRAPH}\"\ntype_name = \"acacia.behavior.behaviorgraph\"\ncontent_group = 1\n\
         offset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://assets/guard.acaciagraph\"]\n"
    );
    let mut server = AssetServer::new();
    server.add_provider(provider);
    server.add_catalog(TomlCatalog::from_toml(&catalog).expect("the catalog parses"));
    let mut harness = ScriptHarness::new();
    harness.insert_resource(server);
    let agents: Vec<Entity> = (0..count)
        .map(|index| {
            let node = harness.spawn();
            harness.attach(node, Guard::default());
            harness.script::<Guard, _>(node, |guard, _| *guard.brain.leaves_mut() = Agent::usual(index as u32));
            node
        })
        .collect();
    (harness, agents)
}

/// Agents that have lived a while, each then changed by `change`. What
/// they grew and freed by then has settled the heap, on whose layout the cost
/// of the allocations a tick makes depends.
fn playing(count: usize, change: impl Fn(&mut Agent)) -> (ScriptHarness, Vec<Entity>) {
    let (mut harness, agents) = attached(count);
    frames(&mut harness, LIVED);
    for &agent in &agents {
        harness.script::<Guard, _>(agent, |guard, _| change(guard.brain.leaves_mut()));
    }
    frames(&mut harness, FRAMES);
    (harness, agents)
}

fn frames(harness: &mut ScriptHarness, count: u32) {
    for _ in 0..count {
        harness.update();
    }
}

/// What `read` finds in every agent's brain.
fn read<T>(harness: &mut ScriptHarness, agents: &[Entity], read: impl Fn(&AgentBrain<Agent>) -> T) -> Vec<T> {
    agents
        .iter()
        .map(|&agent| harness.script::<Guard, _>(agent, |guard, _| read(&guard.brain)))
        .collect()
}

/// How much each agent's `counter` grew over the frames `measure` runs.
fn growth(
    harness: &mut ScriptHarness,
    agents: &[Entity],
    counter: fn(&AgentBrain<Agent>) -> [u32; 4],
    measure: impl FnOnce(&mut ScriptHarness),
) -> Vec<[u32; 4]> {
    let before = read(harness, agents, counter);
    measure(harness);
    let after = read(harness, agents, counter);
    before
        .iter()
        .zip(after)
        .map(|(before, after)| std::array::from_fn(|index| after[index] - before[index]))
        .collect()
}

/// The looks, walked ticks, ended walks and entered states of an agent.
fn activity(brain: &AgentBrain<Agent>) -> [u32; 4] {
    let agent = brain.leaves();
    [agent.looks, agent.walked, agent.walks_ended, agent.states_entered]
}

fn benchmark_suite(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("behavior");
    criterion_parameterized_cases!(
        group,
        [("behavior.tick.100", 100_usize), ("behavior.tick.1000", 1_000_usize)],
        |b, &count: &usize| {
            let (mut harness, agents) = playing(count, |_| {});
            let grown = growth(&mut harness, &agents, activity, |harness| {
                b.iter(|| frames(harness, FRAMES))
            });
            assert!(
                grown.iter().all(|&[looks, ..]| looks == FRAMES),
                "an agent was not ticked"
            );
            let [ended, entered] = [2, 3].map(|index| grown.iter().filter(|grown| grown[index] > 0).count());
            assert!(ended > count / 2, "{ended} of {count} agents ended a walk");
            assert!(
                entered > count / 4 && entered < count,
                "{entered} of {count} agents changed state"
            );
        },
    );
    criterion_case!(group, "behavior.unchanged.1000", |b| {
        let (mut harness, agents) = playing(1_000, Agent::walk_on);
        let grown = growth(&mut harness, &agents, activity, |harness| {
            b.iter(|| frames(harness, FRAMES))
        });
        assert!(
            grown.iter().all(|&grown| grown == [FRAMES, FRAMES, 0, 0]),
            "an agent did not just walk on"
        );
    });
    criterion_case!(group, "behavior.change-state.1000", |b| {
        let (mut harness, agents) = playing(1_000, |agent| agent.look_period = 1);
        let grown = growth(&mut harness, &agents, activity, |harness| {
            b.iter(|| frames(harness, FRAMES))
        });
        assert!(
            grown.iter().all(|&[.., entered]| entered == FRAMES),
            "an agent kept its state for a frame"
        );
    });
    // The walk of `behavior.unchanged.1000`, with notes taken on each tick.
    criterion_case!(group, "behavior.blackboard.1000", |b| {
        let visits = |brain: &AgentBrain<Agent>| [brain.scratch().get_or_default(VISITS, 0), 0, 0, 0];
        let (mut harness, agents) = playing(1_000, |agent| {
            agent.walk_on();
            agent.takes_notes = true;
        });
        let grown = growth(&mut harness, &agents, visits, |harness| {
            b.iter(|| frames(harness, FRAMES))
        });
        assert!(
            grown.iter().all(|&[visits, ..]| visits == FRAMES),
            "an agent took no notes"
        );
    });
    criterion_case!(group, "behavior.start.1000", |b| {
        let (mut harness, agents) = attached(1_000);
        let idle = read(&mut harness, &agents, |brain| brain.active_asset().is_none());
        assert!(idle.iter().all(|&idle| idle), "an agent started before it was measured");
        b.iter(|| harness.update());
        let started = read(&mut harness, &agents, |brain| {
            brain.leaves().states_entered == 1 && brain.current_state() == Some("Patrol")
        });
        assert!(
            started.iter().all(|&started| started),
            "an agent did not start its patrol"
        );
    });
    group.finish();
    assert_one_thread();
}

/// Work shared out to a pool would be split by the number of cores, and so
/// would its count. A pool's threads outlive the work, so they show here.
fn assert_one_thread() {
    let threads = std::fs::read_dir("/proc/self/task").expect("Linux lists the threads of a process");
    assert_eq!(threads.count(), 1, "the frames ran on a worker pool");
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
