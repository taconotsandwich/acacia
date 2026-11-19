use acacia_core::AssetId;
use acacia_graph::{
    DiagnosticSeverity, GraphAssetValue, GraphDiagnostics, GraphDocument, GraphElementId,
    GraphSchemaProvider, GraphValue, NodeId,
};

use super::super::keys::key_ref;
use super::super::{BehaviorGraphDescriptorKeys as Keys, BehaviorGraphSchema};
use super::{Author, choice, field, load_manifest};

const MANIFEST: &str = r#"{
  "schemaVersion": 1,
  "leaves": [],
  "tasks": [{
    "id": "game.play", "fullName": "Game.Play", "name": "Play",
    "category": null, "tooltip": null,
    "fields": [
      {"name": "Target", "kind": "identifier", "identifierType": "Game.Target",
       "required": false, "default": 0},
      {"name": "Thing", "kind": "assetRef", "assetType": "game.thing",
       "required": false, "default": null,
       "claim": {"group": "thing", "with": ["Target"]}},
      {"name": "Key", "kind": "identifier", "identifierType": "Game.Key",
       "required": false, "default": 0,
       "claim": {"group": "key", "heldWhile": "Completion",
                 "heldValue": "WhenFinished", "zeroIsFree": true}},
      {"name": "Completion", "kind": "enum", "enumType": "Game.Completion",
       "values": ["Immediately", "WhenFinished"],
       "required": false, "default": "WhenFinished"}
    ]
  }, {
    "id": "game.other", "fullName": "Game.Other", "name": "Other",
    "category": null, "tooltip": null,
    "fields": [
      {"name": "Key", "kind": "identifier", "identifierType": "Game.Key",
       "required": false, "default": 0,
       "claim": {"group": "other", "zeroIsFree": true}}
    ]
  }]
}"#;

const PLAY: &str = "acacia.behavior.task.game.play";
const OTHER: &str = "acacia.behavior.task.game.other";
const IMMEDIATELY: &str = "acacia.behavior.task_enum.Game.Completion.Immediately";
const CONFLICT: &str = "behavior.task_claim_conflict";

fn author() -> Author {
    Author::with_catalog(load_manifest(MANIFEST))
}

fn validate(document: &GraphDocument) -> GraphDiagnostics {
    let mut out = GraphDiagnostics::new();
    BehaviorGraphSchema::new(load_manifest(MANIFEST)).validate(document, &mut out);
    out
}

fn conflicts(document: &GraphDocument) -> Vec<(Option<GraphElementId>, String)> {
    validate(document)
        .iter()
        .filter(|diagnostic| diagnostic.code == CONFLICT)
        .map(|diagnostic| {
            assert_eq!(diagnostic.severity, DiagnosticSeverity::Warning);
            let property = diagnostic.property.as_ref().expect("the field is named");
            (diagnostic.element, property.key.as_str().to_string())
        })
        .collect()
}

/// A `Parallel` at the top of a tree, ready for children.
fn parallel(author: &mut Author) -> NodeId {
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Root");
    author.add(Keys::NODE_PARALLEL, Some(tree))
}

fn task(author: &mut Author, key: &str, parent: NodeId, order: i32, claimed: u64) -> NodeId {
    let task = author.add(key, Some(parent));
    author.node_mut(task).order = Some(order);
    author.set(task, &field("Key"), GraphValue::U64(claimed));
    task
}

fn thing(asset: AssetId) -> GraphValue {
    GraphValue::Asset(GraphAssetValue {
        asset,
        expected: None,
    })
}

#[test]
fn the_later_of_two_holders_in_one_parallel_is_told_which_field_conflicts() {
    let mut author = author();
    let parallel = parallel(&mut author);
    task(&mut author, PLAY, parallel, 0, 5);
    let later = task(&mut author, PLAY, parallel, 1, 5);

    assert_eq!(
        conflicts(&author.document),
        [(Some(GraphElementId::Node(later)), field("Key"))]
    );
}

#[test]
fn a_claim_covers_every_value_it_is_declared_with() {
    let mut author = author();
    let parallel = parallel(&mut author);
    let asset = AssetId::new();
    let first = task(&mut author, PLAY, parallel, 0, 0);
    let second = task(&mut author, PLAY, parallel, 1, 0);
    author.set(first, &field("Thing"), thing(asset));
    author.set(second, &field("Thing"), thing(asset));

    author.set(first, &field("Target"), GraphValue::U64(1));
    author.set(second, &field("Target"), GraphValue::U64(2));
    assert_eq!(conflicts(&author.document), [], "different targets");

    author.set(second, &field("Target"), GraphValue::U64(1));
    assert_eq!(
        conflicts(&author.document),
        [(Some(GraphElementId::Node(second)), field("Thing"))]
    );
}

#[test]
fn a_task_that_does_not_keep_its_claim_while_it_runs_leaves_it_free() {
    let mut author = author();
    let parallel = parallel(&mut author);
    let first = task(&mut author, PLAY, parallel, 0, 5);
    task(&mut author, PLAY, parallel, 1, 5);

    author.set(first, &field("Completion"), choice(IMMEDIATELY));

    assert_eq!(conflicts(&author.document), []);
}

#[test]
fn zero_is_a_free_claim_where_declared() {
    let mut author = author();
    let parallel = parallel(&mut author);
    task(&mut author, PLAY, parallel, 0, 0);
    task(&mut author, PLAY, parallel, 1, 0);

    assert_eq!(conflicts(&author.document), []);
}

#[test]
fn claims_of_different_groups_or_values_do_not_meet() {
    let mut author = author();
    let parallel = parallel(&mut author);
    task(&mut author, PLAY, parallel, 0, 5);
    task(&mut author, PLAY, parallel, 1, 6);
    task(&mut author, OTHER, parallel, 2, 5);

    assert_eq!(conflicts(&author.document), []);
}

#[test]
fn gameplay_and_body_regions_of_a_parallel_may_claim_one_thing() {
    let mut author = author();
    let parallel = parallel(&mut author);
    for (order, name) in [(0, "Gameplay"), (1, "Body")] {
        let run = author.add(Keys::NODE_RUN, Some(parallel));
        author.node_mut(run).order = Some(order);
        let machine = author.named(Keys::NODE_FSM, run, name);
        let state = author.initial_state(machine, "Idle");
        let tree = author.named(Keys::NODE_BT, state, "Tree");
        task(&mut author, PLAY, tree, 0, 5);
    }

    assert_eq!(conflicts(&author.document), []);
}

#[test]
fn siblings_that_run_one_after_another_may_claim_one_thing() {
    let mut author = author();
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Root");
    let sequence = author.add(Keys::NODE_SEQUENCE, Some(tree));
    task(&mut author, PLAY, sequence, 0, 5);
    task(&mut author, PLAY, sequence, 1, 5);

    assert_eq!(conflicts(&author.document), [], "sequence children");

    let mut author = self::author();
    let root = author.root();
    let machine = author.named(Keys::NODE_FSM, root, "Machine");
    for (name, initial) in [("A", true), ("B", false)] {
        let state = if initial {
            author.initial_state(machine, name)
        } else {
            author.named(Keys::NODE_STATE, machine, name)
        };
        let tree = author.named(Keys::NODE_BT, state, "Tree");
        task(&mut author, PLAY, tree, 0, 5);
    }

    assert_eq!(conflicts(&author.document), [], "sibling states");
}

#[test]
fn a_task_a_composite_shelters_is_not_proven_to_start_with_its_cousins() {
    let mut author = author();
    let parallel = parallel(&mut author);
    task(&mut author, PLAY, parallel, 0, 5);
    let sequence = author.add(Keys::NODE_SEQUENCE, Some(parallel));
    author.node_mut(sequence).order = Some(1);
    task(&mut author, PLAY, sequence, 0, 5);

    assert_eq!(conflicts(&author.document), []);
}

#[test]
fn a_conflict_warns_and_does_not_stop_the_graph_validating() {
    let mut author = author();
    let parallel = parallel(&mut author);
    task(&mut author, PLAY, parallel, 0, 5);
    task(&mut author, PLAY, parallel, 1, 5);

    let diagnostics = validate(&author.document);

    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code != CONFLICT
                || diagnostic.severity == DiagnosticSeverity::Warning)
    );
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.property == Some(key_ref(&field("Key"))))
    );
}
