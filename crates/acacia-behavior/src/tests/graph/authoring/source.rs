use acacia_graph::NodeId;

use crate::{BehaviorGraph, BehaviorVm, GraphError, LayerStatus, LeafKind, LeafResult, VmYield};

use super::super::{BehaviorGraphDescriptorKeys as Keys, authored_revision};
use super::{Author, compile, runtime_bytes, text};

/// The settled shape: a root Parallel running a gameplay and a body state machine, each state
/// running a tree.
struct Settled {
    author: Author,
    parallel: NodeId,
    gameplay: NodeId,
    grounded: NodeId,
    strike: NodeId,
    body: NodeId,
    locomotion: NodeId,
    walk: NodeId,
}

fn settled() -> Settled {
    let mut author = Author::new();
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Root");
    let parallel = author.add(Keys::NODE_PARALLEL, Some(tree));

    let gameplay_run = author.add(Keys::NODE_RUN, Some(parallel));
    author.node_mut(gameplay_run).order = Some(0);
    let gameplay = author.named(Keys::NODE_FSM, gameplay_run, "Gameplay");
    let grounded = author.initial_state(gameplay, "Grounded");
    let grounded_tree = author.named(Keys::NODE_BT, grounded, "GroundedTree");
    let strike = author.leaf(Keys::NODE_TASK, grounded_tree, "Strike");

    let body_run = author.add(Keys::NODE_RUN, Some(parallel));
    author.node_mut(body_run).order = Some(1);
    let body = author.named(Keys::NODE_FSM, body_run, "Body");
    let locomotion = author.initial_state(body, "Locomotion");
    let locomotion_tree = author.named(Keys::NODE_BT, locomotion, "LocomotionTree");
    let walk = author.leaf(Keys::NODE_TASK, locomotion_tree, "Walk");

    Settled {
        author,
        parallel,
        gameplay,
        grounded,
        strike,
        body,
        locomotion,
        walk,
    }
}

fn loaded(author: &Author) -> BehaviorGraph {
    BehaviorGraph::from_runtime_bytes(&runtime_bytes(&compile(&author.document)))
        .expect("the runtime loads the graph")
}

/// Two ticks, so the states are entered and their tasks are running.
fn running(graph: BehaviorGraph) -> BehaviorVm {
    let mut vm = BehaviorVm::new(graph);
    for _ in 0..2 {
        let mut yielded = vm.begin_tick(0.25).expect("the tick begins");
        loop {
            yielded = match yielded {
                VmYield::Complete(_) => break,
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
    vm
}

fn id(node: NodeId) -> u128 {
    node.uuid().as_u128()
}

#[test]
fn a_compiled_graph_names_the_document_and_revision_it_came_from() {
    let settled = settled();
    let document = &settled.author.document;

    let graph = loaded(&settled.author);
    let source = graph.source().expect("an authored graph has a source");

    assert_eq!(source.graph(), document.id.uuid().as_u128());
    assert_eq!(Some(source.revision()), authored_revision(document));
    assert_ne!(source.revision(), 0);
    let gameplay = graph.region_id("Gameplay").expect("the gameplay region");
    assert_eq!(source.region(gameplay), id(settled.gameplay));
    let body = graph.region_id("Body").expect("the body region");
    assert_eq!(source.region(body), id(settled.body));
}

#[test]
fn every_running_element_under_run_leads_back_to_its_authored_node() {
    let settled = settled();
    let inspection = running(loaded(&settled.author)).inspect();

    let states = inspection
        .states
        .iter()
        .map(|state| (state.state.as_str(), state.source))
        .collect::<Vec<_>>();
    assert_eq!(
        states,
        [
            ("Grounded", Some(id(settled.grounded))),
            ("Locomotion", Some(id(settled.locomotion))),
        ]
    );

    let tasks = inspection
        .tasks
        .iter()
        .map(|task| (task.leaf.as_str(), task.source))
        .collect::<Vec<_>>();
    assert_eq!(
        tasks,
        [
            ("Strike", Some(id(settled.strike))),
            ("Walk", Some(id(settled.walk))),
        ]
    );

    let node_sources = inspection
        .nodes
        .iter()
        .filter_map(|node| node.source)
        .collect::<Vec<_>>();
    for authored in [settled.parallel, settled.strike, settled.walk] {
        assert!(node_sources.contains(&id(authored)));
    }
    assert_eq!(node_sources.len(), inspection.nodes.len());
    assert!(
        inspection
            .history
            .iter()
            .any(|entry| entry.source == Some(id(settled.walk)))
    );
    assert!(
        inspection
            .history
            .iter()
            .all(|entry| entry.graph == inspection.source)
    );
}

#[test]
fn moving_a_node_keeps_the_revision_and_changing_what_it_does_does_not() {
    let mut settled = settled();
    let revision = authored_revision(&settled.author.document).expect("the document compiles");

    settled.author.node_mut(settled.walk).position = [640.0, 480.0];
    assert_eq!(authored_revision(&settled.author.document), Some(revision));

    settled
        .author
        .set(settled.walk, Keys::PROPERTY_LEAF, text("Run"));
    let changed = authored_revision(&settled.author.document).expect("the document compiles");
    assert_ne!(changed, revision);
    assert_eq!(
        loaded(&settled.author)
            .source()
            .expect("an authored graph has a source")
            .revision(),
        changed
    );
}

#[test]
fn a_document_that_does_not_compile_has_no_revision() {
    let mut settled = settled();
    settled
        .author
        .set(settled.walk, Keys::PROPERTY_LEAF, text(""));

    assert_eq!(authored_revision(&settled.author.document), None);
}

#[test]
fn bytes_past_the_source_table_are_refused() {
    let settled = settled();
    let mut bytes = runtime_bytes(&compile(&settled.author.document));
    bytes.push(0);

    assert!(matches!(
        BehaviorGraph::from_runtime_bytes(&bytes),
        Err(GraphError::TrailingBytes)
    ));
}
