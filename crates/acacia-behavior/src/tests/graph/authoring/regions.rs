use acacia_graph::{GraphSchemaProvider, GraphValue};

use crate::{
    BehaviorGraph, BehaviorVm, ExecutionPhase, LayerStatus, LeafKind, LeafResult, RootCompletion,
    VmYield,
};

use super::super::keys::key_ref;
use super::super::{BehaviorGraphDescriptorKeys as Keys, BehaviorGraphSchema, BehaviorTaskCatalog};
use super::{Author, choice, compile, runtime_bytes};

/// Runs a compiled document on the real runtime, answering every leaf.
struct Run {
    vm: BehaviorVm,
    true_conditions: Vec<&'static str>,
    succeeding_tasks: Vec<&'static str>,
    tasks: Vec<String>,
}

impl Run {
    fn new(document: &acacia_graph::GraphDocument) -> Self {
        let graph = BehaviorGraph::from_runtime_bytes(&runtime_bytes(&compile(document)))
            .expect("the runtime loads the graph");
        Self {
            vm: BehaviorVm::new(graph),
            true_conditions: Vec::new(),
            succeeding_tasks: Vec::new(),
            tasks: Vec::new(),
        }
    }

    fn tick(&mut self) {
        let mut yielded = self.vm.begin_tick(0.25).expect("the tick begins");
        loop {
            yielded = match yielded {
                VmYield::Complete(_) => return,
                VmYield::Leaf(request) => {
                    let name = self.vm.graph().required_leaves()[request.index as usize]
                        .name()
                        .to_string();
                    let result = match request.kind {
                        LeafKind::Condition => {
                            LeafResult::Condition(self.true_conditions.contains(&name.as_str()))
                        }
                        LeafKind::Action => LeafResult::Action,
                        LeafKind::Task => {
                            let done = self.succeeding_tasks.contains(&name.as_str());
                            self.tasks.push(name);
                            LeafResult::Task(if done {
                                LayerStatus::Success
                            } else {
                                LayerStatus::Running
                            })
                        }
                    };
                    self.vm.submit(result).expect("the leaf result is accepted")
                }
                _ => self.vm.continue_event().expect("the event is delivered"),
            };
        }
    }

    fn path(&self) -> Vec<String> {
        self.vm.capture_snapshot().active_path().to_vec()
    }
}

#[test]
fn every_template_compiles_and_the_runtime_loads_it() {
    let schema = BehaviorGraphSchema::new(BehaviorTaskCatalog::absent()).schema();

    assert_eq!(schema.templates.len(), 2);
    for template in &schema.templates {
        let bytes = runtime_bytes(&compile(&template.document));
        BehaviorGraph::from_runtime_bytes(&bytes).expect("the runtime loads the template");
    }
}

#[test]
fn the_parallel_template_runs_both_state_machines_from_one_graph() {
    let schema = BehaviorGraphSchema::new(BehaviorTaskCatalog::absent()).schema();
    let template = schema
        .template(&key_ref(Keys::TEMPLATE_PARALLEL_REGIONS).key)
        .expect("the template");

    let mut run = Run::new(&template.document);
    run.tick();

    assert_eq!(run.path(), ["Root:bt", "Gameplay:Idle", "Body:Idle"]);
}

#[test]
fn an_authored_parallel_graph_moves_each_state_machine_on_its_own() {
    let mut author = Author::new();
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Root");
    let parallel = author.add(Keys::NODE_PARALLEL, Some(tree));

    let gameplay_run = author.add(Keys::NODE_RUN, Some(parallel));
    author.node_mut(gameplay_run).order = Some(0);
    let gameplay = author.named(Keys::NODE_FSM, gameplay_run, "Gameplay");
    let grounded = author.initial_state(gameplay, "Grounded");
    let attacking = author.named(Keys::NODE_STATE, gameplay, "Attacking");
    let attack_tree = author.named(Keys::NODE_BT, attacking, "AttackTree");
    author.leaf(Keys::NODE_TASK, attack_tree, "Strike");
    let attack = author.transition(grounded, attacking);
    author.set_edge(
        attack,
        Keys::PROPERTY_CONDITION,
        super::text("AttackPressed"),
    );

    let body_run = author.add(Keys::NODE_RUN, Some(parallel));
    author.node_mut(body_run).order = Some(1);
    let body = author.named(Keys::NODE_FSM, body_run, "Body");
    let locomotion = author.initial_state(body, "Locomotion");
    let pivot = author.named(Keys::NODE_STATE, body, "Pivot");
    let turn = author.transition(locomotion, pivot);
    author.set_edge(turn, Keys::PROPERTY_CONDITION, super::text("BodyPivot"));

    let mut run = Run::new(&author.document);
    run.tick();
    assert_eq!(
        run.path(),
        ["Root:bt", "Gameplay:Grounded", "Body:Locomotion"]
    );

    run.true_conditions = vec!["BodyPivot"];
    run.tick();
    assert_eq!(run.path(), ["Root:bt", "Gameplay:Grounded", "Body:Pivot"]);

    run.true_conditions = vec!["AttackPressed"];
    run.tick();
    assert_eq!(
        run.path(),
        [
            "Root:bt",
            "Gameplay:Attacking",
            "AttackTree:bt",
            "Body:Pivot"
        ]
    );
    run.tick();
    assert!(run.tasks.iter().any(|task| task == "Strike"));
    assert_eq!(run.vm.phase(), ExecutionPhase::Active);
}

#[test]
fn finish_authored_on_the_root_ends_the_execution_where_repeat_does_not() {
    let graph = |completion: &str| {
        let mut author = Author::new();
        let root = author.root();
        author.set(root, Keys::PROPERTY_COMPLETION, choice(completion));
        let tree = author.named(Keys::NODE_BT, root, "Tree");
        author.leaf(Keys::NODE_TASK, tree, "Done");
        author.document
    };

    let finish = graph(Keys::COMPLETION_FINISH);
    let mut run = Run::new(&finish);
    assert_eq!(run.vm.graph().root_completion(), RootCompletion::Finish);
    run.succeeding_tasks = vec!["Done"];
    run.tick();
    assert_eq!(run.vm.phase(), ExecutionPhase::Finished);

    let repeat = graph(Keys::COMPLETION_REPEAT);
    let mut run = Run::new(&repeat);
    assert_eq!(run.vm.graph().root_completion(), RootCompletion::Repeat);
    run.succeeding_tasks = vec!["Done"];
    run.tick();
    assert_eq!(run.vm.phase(), ExecutionPhase::Active);
}

#[test]
fn a_transition_on_the_body_status_follows_the_body() {
    let mut author = Author::new();
    let root = author.root();
    let fsm = author.named(Keys::NODE_FSM, root, "Main");
    let working = author.initial_state(fsm, "Working");
    let body = author.named(Keys::NODE_BT, working, "Work");
    author.leaf(Keys::NODE_TASK, body, "Step");
    let done = author.named(Keys::NODE_STATE, fsm, "Done");
    let edge = author.transition(working, done);
    author.set_edge(edge, Keys::PROPERTY_ON_STATUS, choice(Keys::STATUS_SUCCESS));
    author.set_edge(edge, Keys::PROPERTY_DELAY, GraphValue::F64(0.0));

    let mut run = Run::new(&author.document);
    run.succeeding_tasks = vec!["Step"];
    run.tick();
    run.tick();
    run.tick();

    assert_eq!(run.path(), ["Main:Done"]);
}
