//! The provider reading a real world: an authored graph, loaded the way a brain loads it, running on
//! an entity. Real sessions are covered by the play child's and the editor's own tests.

use acacia_behavior::authoring::{
    BEHAVIOR_GRAPH_DOMAIN_VERSION, BehaviorGraphCompiler, BehaviorGraphDescriptorKeys as Keys, BehaviorGraphSchema,
    BehaviorTaskCatalog, authored_revision, behavior_graph_domain,
};
use acacia_behavior::engine::behavior_graph_from_runtime_bytes;
use acacia_behavior::inspection::{
    BEHAVIOR_COMMAND_PAYLOAD, BEHAVIOR_INSPECTION_DOMAIN, BEHAVIOR_RECORD_PAYLOAD, BehaviorCommand, BehaviorRecord,
};
use acacia_behavior::{
    BehaviorInstance, BehaviorInstanceId, BehaviorOwner, BehaviorRuntimeSet, BehaviorVm, LayerStatus, LeafKind,
    LeafResult, VmYield,
};
use acacia_binary::value::Value;
use acacia_binary::{BinaryError, binary_value, typed_payload};
use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_graph::{
    DescriptorKey, DescriptorRef, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext, GraphCompiler,
    GraphDocument, GraphId, GraphSchema, GraphSchemaProvider, GraphTargetProfile, GraphValue, NodeId, descriptor,
};
use acacia_inspection::{GraphRevision, InspectionProvider, InspectionProviderError, InspectionRecord};
use base64::Engine;
use uuid::Uuid;

/// The provider `BehaviorPlugin` registers for the behavior domain.
fn inspector() -> Box<dyn InspectionProvider> {
    crate::initialize_editor_registry();
    let provider = acacia_behavior::inspection::behavior_inspection_provider();
    assert_eq!(provider.domain(), BEHAVIOR_INSPECTION_DOMAIN);
    provider
}

fn key(key: &str) -> DescriptorKey {
    descriptor(key).expect("a behavior key").key
}

struct Author {
    schema: GraphSchema,
    document: GraphDocument,
}

impl Author {
    fn add(&mut self, kind: &str, parent: Option<NodeId>) -> NodeId {
        let parent = parent.map(|id| self.document.node(id).expect("the parent exists"));
        let node = self
            .schema
            .node_kind(&key(kind))
            .expect("the schema declares the kind")
            .instantiate([0.0, 0.0], parent)
            .expect("the kind stands here");
        let id = node.id;
        self.document.nodes.push(node);
        id
    }

    fn set(&mut self, node: NodeId, property: &str, value: GraphValue) {
        self.document
            .nodes
            .iter_mut()
            .find(|candidate| candidate.id == node)
            .expect("the node exists")
            .properties
            .insert(key(property), value);
    }

    fn named(&mut self, kind: &str, parent: NodeId, name: &str) -> NodeId {
        let node = self.add(kind, Some(parent));
        self.set(node, Keys::PROPERTY_NAME, GraphValue::String(name.to_owned()));
        node
    }

    fn leaf(&mut self, kind: &str, parent: NodeId, leaf: &str, order: i32) -> NodeId {
        let node = self.add(kind, Some(parent));
        self.set(node, Keys::PROPERTY_LEAF, GraphValue::String(leaf.to_owned()));
        self.order(node, order);
        node
    }

    fn order(&mut self, node: NodeId, order: i32) {
        self.document
            .nodes
            .iter_mut()
            .find(|candidate| candidate.id == node)
            .expect("the node exists")
            .order = Some(order);
    }

    /// A Run holding a state machine whose one state runs a tree. Returns the state and the tree.
    fn run_state_machine(&mut self, parallel: NodeId, order: i32, name: &str, state: &str) -> (NodeId, NodeId) {
        let run = self.add(Keys::NODE_RUN, Some(parallel));
        self.order(run, order);
        let machine = self.named(Keys::NODE_FSM, run, name);
        let state_node = self.named(Keys::NODE_STATE, machine, state);
        self.set(state_node, Keys::PROPERTY_INITIAL, GraphValue::Bool(true));
        let tree = self.named(Keys::NODE_BT, state_node, &format!("{state}Tree"));
        (state_node, tree)
    }
}

/// The settled shape: a root Parallel running a gameplay and a body state machine. Grounded strikes
/// once `Ready` holds, and Locomotion walks.
struct Settled {
    document: GraphDocument,
    grounded: NodeId,
    locomotion: NodeId,
    strike: NodeId,
    walk: NodeId,
}

fn settled() -> Settled {
    let mut author = Author {
        schema: BehaviorGraphSchema::new(BehaviorTaskCatalog::absent()).schema(),
        document: GraphDocument::new(GraphId::new(), behavior_graph_domain(), BEHAVIOR_GRAPH_DOMAIN_VERSION),
    };
    let root = author.add(Keys::NODE_ROOT, None);
    let tree = author.named(Keys::NODE_BT, root, "Root");
    let parallel = author.add(Keys::NODE_PARALLEL, Some(tree));

    let (grounded, grounded_tree) = author.run_state_machine(parallel, 0, "Gameplay", "Grounded");
    let sequence = author.add(Keys::NODE_SEQUENCE, Some(grounded_tree));
    author.leaf(Keys::NODE_CONDITION, sequence, "Ready", 0);
    let strike = author.leaf(Keys::NODE_TASK, sequence, "Strike", 1);

    let (locomotion, locomotion_tree) = author.run_state_machine(parallel, 1, "Body", "Locomotion");
    let walk = author.leaf(Keys::NODE_TASK, locomotion_tree, "Walk", 0);

    Settled {
        document: author.document,
        grounded,
        locomotion,
        strike,
        walk,
    }
}

struct NoAssets;

impl GraphAssetResolver for NoAssets {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Err(GraphAssetResolveError::Unresolved {
            asset,
            message: "these graphs refer to no asset".to_owned(),
        })
    }
}

/// The bytes a brain loads, read out of the asset the way the managed asset reads them.
fn runtime_bytes(document: &GraphDocument) -> Vec<u8> {
    let target = GraphTargetProfile::default();
    let mut resolver = NoAssets;
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    let output = BehaviorGraphCompiler::new()
        .compile(document, &mut context)
        .unwrap_or_else(|failure| panic!("the graph compiles: {:?}", failure.diagnostics));
    let Value::Table(fields) = binary_value::decode(&output.bytes).expect("a binary value") else {
        panic!("the asset payload is a table");
    };
    let Some(Value::String(encoded)) = fields.get("runtime_bytes_base64") else {
        panic!("the asset carries its runtime bytes");
    };
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .expect("base64")
}

/// A world with one entity running one brain.
struct Running {
    world: World,
    entity: Entity,
    id: Uuid,
    instance: BehaviorInstanceId,
}

impl Running {
    fn new(document: &GraphDocument) -> Self {
        let graph = behavior_graph_from_runtime_bytes(&runtime_bytes(document)).expect("the graph loads");
        let mut world = World::new();
        world.register_component::<BehaviorRuntimeSet>("BehaviorRuntimeSet");
        let entity = world.spawn();
        let id = world.assign_id(entity);
        let mut brains = BehaviorRuntimeSet::default();
        let instance = brains.insert(BehaviorInstance::new(
            BehaviorOwner::new(entity, 1, 1),
            BehaviorVm::new(graph),
        ));
        world.add_component(entity, brains);
        Self {
            world,
            entity,
            id,
            instance,
        }
    }

    /// One tick with every condition false and every task running, unless forced.
    fn tick(&mut self) {
        let brains = self
            .world
            .get_component::<BehaviorRuntimeSet>(self.entity)
            .expect("the entity has brains");
        let mut brain = brains.get(self.instance).expect("the brain lives");
        let vm = brain.vm_mut();
        let mut yielded = vm.begin_tick(0.25).expect("the tick begins");
        loop {
            yielded = match yielded {
                VmYield::Complete(_) => return,
                VmYield::Leaf(request) => vm
                    .submit(match request.kind {
                        LeafKind::Condition => LeafResult::Condition(false),
                        LeafKind::Action => LeafResult::Action,
                        LeafKind::Task => LeafResult::Task(LayerStatus::Running),
                    })
                    .expect("the leaf is answered"),
                _ => vm.continue_event().expect("the event is delivered"),
            };
        }
    }

    /// States entered, and what they run started.
    fn started(document: &GraphDocument) -> Self {
        let mut running = Self::new(document);
        running.tick();
        running.tick();
        running
    }

    fn capture(&self) -> Vec<InspectionRecord> {
        inspector().capture(&self.world, &[]).expect("the capture succeeds")
    }

    fn force(&self, revision: Option<u64>, leaf: u32, value: Option<bool>) -> Vec<u8> {
        typed_payload::encode(
            BEHAVIOR_COMMAND_PAYLOAD,
            &BehaviorCommand::ForceCondition {
                entity: self.id.to_string(),
                instance: self.instance.value(),
                revision,
                leaf,
                value,
            },
        )
        .expect("the command encodes")
    }
}

fn payload(record: &InspectionRecord) -> BehaviorRecord {
    typed_payload::decode(BEHAVIOR_RECORD_PAYLOAD, &record.payload).expect("the panel can read the payload")
}

fn task_named<'a>(records: &'a [InspectionRecord], name: &str) -> Option<&'a InspectionRecord> {
    records
        .iter()
        .find(|record| matches!(payload(record), BehaviorRecord::Task { leaf, .. } if leaf == name))
}

fn ready_leaf(records: &[InspectionRecord]) -> (u32, Option<bool>) {
    records
        .iter()
        .find_map(|record| match payload(record) {
            BehaviorRecord::Brain { conditions, .. } => conditions
                .iter()
                .find(|condition| condition.name == "Ready")
                .map(|condition| (condition.leaf, condition.forced)),
            _ => None,
        })
        .expect("the brain reports its conditions")
}

#[test]
fn every_state_and_task_under_run_carries_all_four_identities() {
    let settled = settled();
    let running = Running::started(&settled.document);
    let records = running.capture();
    let revision = Some(GraphRevision {
        graph: settled.document.id.value(),
        revision: authored_revision(&settled.document).expect("the document compiles"),
    });

    for (name, node) in [("Grounded", settled.grounded), ("Locomotion", settled.locomotion)] {
        let state = records
            .iter()
            .find(|record| matches!(payload(record), BehaviorRecord::State { state, .. } if state == name))
            .unwrap_or_else(|| panic!("{name} is reported"));
        assert_eq!(state.identity.entity, running.id);
        assert_eq!(state.identity.graph_revision, revision);
        assert!(state.identity.execution.is_some());
        assert_eq!(state.identity.source_node, Some(node.value()));
    }

    let walk = task_named(&records, "Walk").expect("the body's task is running");
    assert_eq!(walk.identity.entity, running.id);
    assert_eq!(walk.identity.graph_revision, revision);
    assert!(walk.identity.execution.is_some());
    assert_eq!(walk.identity.source_node, Some(settled.walk.value()));
    assert!(task_named(&records, "Strike").is_none(), "Ready has not held");

    assert!(records.iter().any(|record| {
        record.identity.source_node == Some(settled.walk.value())
            && matches!(
                payload(record),
                BehaviorRecord::History { event, .. } if event == "task_started"
            )
    }));
}

#[test]
fn a_forced_condition_changes_what_the_brain_does_and_the_answer_says_so() {
    let settled = settled();
    let mut running = Running::started(&settled.document);
    let (ready, forced) = ready_leaf(&running.capture());
    assert_eq!(forced, None);

    let revision = authored_revision(&settled.document);
    let command = running.force(revision, ready, Some(true));
    let answer = inspector()
        .command(&mut running.world, &command)
        .expect("the brain runs this revision");
    assert_eq!(ready_leaf(&answer), (ready, Some(true)));

    running.tick();
    let strike = running.capture();
    let strike = task_named(&strike, "Strike").expect("the forced condition let it start");
    assert_eq!(strike.identity.source_node, Some(settled.strike.value()));

    let command = running.force(revision, ready, None);
    inspector()
        .command(&mut running.world, &command)
        .expect("the brain runs this revision");
    assert_eq!(ready_leaf(&running.capture()), (ready, None));
}

#[test]
fn a_command_for_another_revision_is_refused_and_changes_nothing() {
    let settled = settled();
    let mut running = Running::started(&settled.document);
    let (ready, _) = ready_leaf(&running.capture());
    let stale = authored_revision(&settled.document).map(|revision| revision ^ 1);

    let command = running.force(stale, ready, Some(true));
    let refused = inspector()
        .command(&mut running.world, &command)
        .expect_err("the brain runs another revision");

    assert!(refused.to_string().contains("revision"), "{refused}");
    assert_eq!(ready_leaf(&running.capture()), (ready, None));
}

#[test]
fn a_command_that_finds_no_brain_says_what_it_missed() {
    let settled = settled();
    let mut running = Running::started(&settled.document);
    let revision = authored_revision(&settled.document);
    let (ready, _) = ready_leaf(&running.capture());

    let not_command = inspector()
        .command(&mut running.world, b"\xff")
        .expect_err("not a command");
    assert!(
        matches!(not_command, InspectionProviderError::InvalidCommand(_)),
        "expected InvalidCommand, got {not_command:?}"
    );
    let source = std::error::Error::source(&not_command)
        .and_then(|err| err.downcast_ref::<BinaryError>())
        .expect("InvalidCommand must expose its BinaryError source");
    assert!(
        matches!(source, BinaryError::Deserialize(_)),
        "expected BinaryError::Deserialize source, got {source:?}"
    );

    let elsewhere = typed_payload::encode(
        BEHAVIOR_COMMAND_PAYLOAD,
        &BehaviorCommand::ForceCondition {
            entity: Uuid::from_u128(1).to_string(),
            instance: running.instance.value(),
            revision,
            leaf: ready,
            value: Some(true),
        },
    )
    .expect("the command encodes");
    let no_entity = inspector()
        .command(&mut running.world, &elsewhere)
        .expect_err("no such entity");
    assert!(no_entity.to_string().contains("no entity"), "{no_entity}");

    let released = typed_payload::encode(
        BEHAVIOR_COMMAND_PAYLOAD,
        &BehaviorCommand::ForceCondition {
            entity: running.id.to_string(),
            instance: BehaviorInstanceId::INVALID.value(),
            revision,
            leaf: ready,
            value: Some(true),
        },
    )
    .expect("the command encodes");
    let no_brain = inspector()
        .command(&mut running.world, &released)
        .expect_err("no such brain");
    assert!(no_brain.to_string().contains("no longer"), "{no_brain}");
}
