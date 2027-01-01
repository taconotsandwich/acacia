//! The brain of a Rust script when its owner ends: the detach hook this crate
//! registers ends one that its script did not.

use acacia_app::App;
use acacia_behavior::script::{AgentBrain, BehaviorGraph, behavior_leaves};
use acacia_behavior::{BehaviorPlugin, BtNodeKind, ExitCause, LayerStatus};
use acacia_binary::binary_value::encode_table;
use acacia_binary::value::{Table, Value};
use acacia_core::{Asset, AssetId, AssetRef};
use acacia_ecs::Entity;
use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
use acacia_loader::{AssetServer, MemoryProvider, TomlCatalog};
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{OnDestroy, ScriptCtx, Update, script};
use base64::Engine;

use super::native::graph;
use super::owner_end::{Exits, HOLD, Witness, register_hold};

/// The one leaf the test graph leaves to its brain.
#[derive(Clone, Default)]
struct Leaves;

#[behavior_leaves]
impl Leaves {
    #[task("Ready")]
    fn ready(_: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> LayerStatus {
        LayerStatus::Running
    }
}

/// Runs its brain, and forgets it when it is destroyed.
#[script]
#[derive(Clone, Default)]
struct Forgetful {
    brain: AgentBrain<Leaves>,
}

impl Update for Forgetful {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.brain.update(cx);
    }
}

/// Runs its brain, and forwards its own destruction to it.
#[script]
#[derive(Clone, Default)]
struct Forwarding {
    brain: AgentBrain<Leaves>,
}

impl Update for Forwarding {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.brain.update(cx);
    }
}

impl OnDestroy for Forwarding {
    fn on_destroy(&mut self, cx: &mut ScriptCtx) {
        self.brain.on_destroy(cx);
    }
}

/// The asset an import writes for a graph of these runtime bytes.
fn graph_asset(runtime_bytes: &[u8]) -> Vec<u8> {
    let encoded = base64::engine::general_purpose::STANDARD.encode(runtime_bytes);
    let fields = [
        ("type", BehaviorGraph::TYPE_NAME.to_string()),
        ("runtime_bytes_base64", encoded),
    ];
    let table: Table = fields
        .map(|(name, value)| (name.to_string(), Value::String(value)))
        .into_iter()
        .collect();
    encode_table(&table).expect("the graph asset encodes")
}

/// A world of the behavior package whose asset server has one graph, an
/// entity to own a brain that runs it, and that entity's witness.
struct Stage {
    harness: ScriptHarness,
    graph: AssetRef<BehaviorGraph>,
    owner: Entity,
    witness: Entity,
}

impl Stage {
    fn new() -> Self {
        crate::register();
        let mut app = App::new();
        app.add_plugin(BehaviorPlugin);
        register_hold(&mut app.world);
        let witness = app.world.spawn();
        app.world.add_component(witness, Exits::default());
        let owner = app.world.spawn();
        app.world.add_component(owner, Witness(witness));

        let id = AssetId::new();
        let mut provider = MemoryProvider::new();
        provider.insert(id, graph_asset(&graph(BtNodeKind::Parallel, HOLD)));
        let catalog = format!(
            "schema = {TOML_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
             [[entries]]\nasset_id = \"{id}\"\ntype_name = \"acacia.behavior.behaviorgraph\"\ncontent_group = 1\n\
             offset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
             keys = [\"project://assets/{id}.acaciagraph\"]\n"
        );
        let mut server = AssetServer::new();
        server.add_provider(provider);
        server.add_catalog(TomlCatalog::from_toml(&catalog).expect("the fixture catalog parses"));
        let mut harness = ScriptHarness::from_app(app);
        harness.insert_resource(server);
        Self {
            harness,
            graph: AssetRef::new(id),
            owner,
            witness,
        }
    }

    /// Updates until the brain's native task holds.
    fn hold(&mut self) {
        self.harness.update();
        self.harness.update();
        assert!(self.exits().is_empty());
    }

    fn exits(&mut self) -> Vec<ExitCause> {
        self.harness.ctx(self.witness, |cx| {
            cx.get::<Exits>().expect("the witness lives").0.clone()
        })
    }
}

#[test]
fn a_brain_its_script_forgets_ends_with_the_script() {
    let mut stage = Stage::new();
    let graph = stage.graph;
    stage.harness.attach(stage.owner, Forgetful::default());
    stage.harness.script::<Forgetful, _>(stage.owner, |script, cx| {
        script.brain.set_graph(cx, graph, false).expect("the graph binds");
    });
    stage.hold();

    stage.harness.destroy(stage.owner);

    assert_eq!(stage.exits(), [ExitCause::OwnerLost]);
}

#[test]
fn a_brain_its_script_dropped_ends_with_the_script() {
    let mut stage = Stage::new();
    let graph = stage.graph;
    stage.harness.attach(stage.owner, Forgetful::default());
    stage.harness.script::<Forgetful, _>(stage.owner, |script, cx| {
        script.brain.set_graph(cx, graph, false).expect("the graph binds");
    });
    stage.hold();
    stage.harness.script::<Forgetful, _>(stage.owner, |script, _| {
        drop(std::mem::take(&mut script.brain));
    });
    assert!(stage.exits().is_empty());

    stage.harness.destroy(stage.owner);

    assert_eq!(stage.exits(), [ExitCause::OwnerLost]);
}

#[test]
fn a_brain_its_script_ends_does_not_end_again() {
    let mut stage = Stage::new();
    let graph = stage.graph;
    stage.harness.attach(stage.owner, Forwarding::default());
    stage.harness.script::<Forwarding, _>(stage.owner, |script, cx| {
        script.brain.set_graph(cx, graph, false).expect("the graph binds");
    });
    stage.hold();

    stage.harness.destroy(stage.owner);

    assert_eq!(stage.exits(), [ExitCause::Cancelled]);
}
