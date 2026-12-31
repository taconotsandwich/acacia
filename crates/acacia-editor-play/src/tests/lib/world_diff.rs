//! Cases for the running world sent as diffs: what a session sends for each
//! change, and what the editor's mirror makes of it.

use acacia_binary::{Table, Value};
use acacia_node::{COMPONENT_METADATA_TABLE, NodeData};
use uuid::Uuid;

use crate::{PlayUICanvasSnapshot, PlayWorldDiff, PlayWorldMirror, PlayWorldQuery, PlayWorldTracker, PlayWorldView};

const HEALTH: &str = "Game.Health";

/// A root node named `name` with one component that carries an enable bit
/// and a field.
fn node(id: u128, name: &str, health: i64) -> NodeData {
    let mut metadata = Table::new();
    metadata.insert("enabled".to_owned(), Value::Boolean(true));
    let mut component = Table::new();
    component.insert(COMPONENT_METADATA_TABLE.to_owned(), Value::Table(metadata));
    component.insert("value".to_owned(), Value::Integer(health));
    let mut components = Table::new();
    components.insert(HEALTH.to_owned(), Value::Table(component));
    NodeData {
        id: Uuid::from_u128(id),
        name: name.into(),
        order: 0,
        parent: None,
        dimension: Some("general".into()),
        transform_3d: None,
        transform_2d: None,
        components,
        scripts: Default::default(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

fn query(since: u64) -> PlayWorldQuery {
    PlayWorldQuery {
        since,
        view: PlayWorldView::default(),
    }
}

fn inspecting(since: u64, id: u128) -> PlayWorldQuery {
    PlayWorldQuery {
        since,
        view: PlayWorldView {
            inspect: Some(Uuid::from_u128(id)),
            ui_canvases: false,
        },
    }
}

fn names(nodes: &[NodeData]) -> Vec<&str> {
    nodes.iter().map(|node| node.name.as_ref()).collect()
}

fn field(node: &NodeData) -> Option<&Value> {
    match node.components.get(HEALTH) {
        Some(Value::Table(component)) => component.get("value"),
        _ => None,
    }
}

/// A tracker and a mirror that already hold `world`.
fn synced(world: Vec<NodeData>) -> (PlayWorldTracker, PlayWorldMirror) {
    let mut tracker = PlayWorldTracker::default();
    let mut mirror = PlayWorldMirror::default();
    let whole = tracker.diff(query(0), world, None);
    assert!(mirror.apply(whole), "a mirror that held nothing holds a world");
    (tracker, mirror)
}

#[test]
fn an_unchanged_world_answers_an_empty_diff() {
    let world = vec![node(1, "Player", 10), node(2, "Enemy", 5)];
    let (mut tracker, mut mirror) = synced(world.clone());
    let revision = mirror.revision();

    let diff = tracker.diff(query(revision), world, None);

    assert!(diff.is_empty(), "nothing changed, got {diff:?}");
    assert_eq!(diff.revision, revision, "an empty diff keeps the revision");
    assert!(!mirror.apply(diff), "an empty diff changes no mirror");
}

#[test]
fn a_spawned_node_travels_alone_and_appears_in_the_mirror() {
    let (mut tracker, mut mirror) = synced(vec![node(1, "Player", 10)]);

    let diff = tracker.diff(
        query(mirror.revision()),
        vec![node(1, "Player", 10), node(2, "Bullet", 1)],
        None,
    );

    assert_eq!(names(&diff.nodes), ["Bullet"], "only the new node travels");
    assert!(!diff.reset && diff.removed.is_empty());
    assert!(mirror.apply(diff));
    assert_eq!(names(mirror.nodes()), ["Player", "Bullet"]);
}

#[test]
fn a_despawned_node_is_named_and_leaves_the_mirror() {
    let (mut tracker, mut mirror) = synced(vec![node(1, "Player", 10), node(2, "Bullet", 1)]);

    let diff = tracker.diff(query(mirror.revision()), vec![node(1, "Player", 10)], None);

    assert!(diff.nodes.is_empty(), "no node changed, got {diff:?}");
    assert_eq!(diff.removed, [Uuid::from_u128(2)]);
    assert!(mirror.apply(diff));
    assert_eq!(names(mirror.nodes()), ["Player"]);
}

#[test]
fn a_changed_node_is_replaced_in_place() {
    let (mut tracker, mut mirror) = synced(vec![node(1, "Player", 10), node(2, "Enemy", 5)]);

    let diff = tracker.diff(
        query(mirror.revision()),
        vec![node(1, "Hero", 10), node(2, "Enemy", 5)],
        None,
    );

    assert_eq!(names(&diff.nodes), ["Hero"]);
    assert!(mirror.apply(diff));
    assert_eq!(names(mirror.nodes()), ["Hero", "Enemy"]);
}

#[test]
fn a_mirror_that_missed_a_revision_is_answered_with_the_whole_world() {
    let (mut tracker, mirror) = synced(vec![node(1, "Player", 10)]);
    let _missed = tracker.diff(
        query(mirror.revision()),
        vec![node(1, "Player", 10), node(2, "Bullet", 1)],
        None,
    );

    let diff = tracker.diff(
        query(mirror.revision()),
        vec![node(1, "Player", 10), node(2, "Bullet", 1)],
        None,
    );

    assert!(diff.reset, "a stale revision must start over, got {diff:?}");
    assert_eq!(names(&diff.nodes), ["Player", "Bullet"]);
}

#[test]
fn only_the_inspected_node_travels_with_its_fields() {
    let mut tracker = PlayWorldTracker::default();
    let world = vec![node(1, "Player", 10), node(2, "Enemy", 5)];

    let whole = tracker.diff(inspecting(0, 2), world.clone(), None);

    let [player, enemy] = &whole.nodes[..] else {
        panic!("both nodes travel, got {whole:?}");
    };
    assert_eq!(field(player), None, "an outline drops component fields");
    assert!(
        matches!(player.components.get(HEALTH), Some(Value::Table(component))
            if component.contains_key(COMPONENT_METADATA_TABLE)),
        "an outline keeps the component and its enable bit"
    );
    assert_eq!(field(enemy), Some(&Value::Integer(5)));

    let moved = tracker.diff(inspecting(whole.revision, 1), world, None);
    assert_eq!(
        names(&moved.nodes),
        ["Player", "Enemy"],
        "a new inspected node travels whole and the old one as an outline"
    );
    assert_eq!(field(&moved.nodes[0]), Some(&Value::Integer(10)));
    assert_eq!(field(&moved.nodes[1]), None);
}

#[test]
fn a_field_change_travels_only_for_the_inspected_node() {
    let mut tracker = PlayWorldTracker::default();
    let whole = tracker.diff(inspecting(0, 1), vec![node(1, "Player", 10), node(2, "Enemy", 5)], None);

    let diff = tracker.diff(
        inspecting(whole.revision, 1),
        vec![node(1, "Player", 9), node(2, "Enemy", 4)],
        None,
    );

    assert_eq!(names(&diff.nodes), ["Player"]);
    assert_eq!(field(&diff.nodes[0]), Some(&Value::Integer(9)));
}

#[test]
fn a_reset_that_repeats_the_world_changes_no_mirror() {
    let world = vec![node(1, "Player", 10)];
    let (_, mut mirror) = synced(world.clone());
    let mut fresh = PlayWorldTracker::default();

    let again = fresh.diff(query(0), world, None);
    assert!(again.reset);

    assert!(
        !mirror.apply(again),
        "the same world sent whole is no change to a mirror that holds it"
    );
}

#[test]
fn the_whole_world_names_the_next_revision() {
    let diff = PlayWorldDiff::whole(query(4), vec![node(1, "Player", 10)], None);

    assert_eq!(diff.revision, 5);
    assert!(diff.reset && !diff.is_empty());
}

#[test]
fn ui_canvases_travel_and_update_the_mirror_when_requested() {
    let first = PlayUICanvasSnapshot {
        node_id: Uuid::from_u128(10),
        presentation: vec![1, 2, 3],
    };
    let second = PlayUICanvasSnapshot {
        node_id: Uuid::from_u128(10),
        presentation: vec![4, 5, 6],
    };
    let with_canvases = |since| PlayWorldQuery {
        since,
        view: PlayWorldView {
            inspect: None,
            ui_canvases: true,
        },
    };
    let mut tracker = PlayWorldTracker::default();
    let mut mirror = PlayWorldMirror::default();
    assert!(mirror.ui_canvases().is_empty());

    let world = vec![node(1, "Player", 10)];
    let whole = tracker.diff(with_canvases(0), world.clone(), Some(vec![first.clone()]));
    assert!(mirror.apply(whole));
    assert_eq!(mirror.ui_canvases().as_slice(), std::slice::from_ref(&first));

    let unchanged = tracker.diff(
        with_canvases(mirror.revision()),
        world.clone(),
        Some(vec![first.clone()]),
    );
    assert!(unchanged.is_empty());
    assert!(!mirror.apply(unchanged));
    assert_eq!(mirror.ui_canvases().as_slice(), std::slice::from_ref(&first));

    let updated = tracker.diff(with_canvases(mirror.revision()), world, Some(vec![second.clone()]));
    assert!(mirror.apply(updated));
    assert_eq!(mirror.ui_canvases().as_slice(), &[second]);
}

#[test]
fn the_fields_read_are_those_of_the_nodes_inspected_now_and_last_time() {
    let mut tracker = PlayWorldTracker::default();
    let world = || vec![node(1, "a", 1), node(2, "b", 1)];
    assert_eq!(tracker.fields_read(inspecting(0, 1)), None, "the whole world is due");

    let revision = tracker.diff(inspecting(0, 1), world(), None).revision;

    assert_eq!(
        tracker.fields_read(inspecting(revision, 2)),
        Some(vec![Uuid::from_u128(1), Uuid::from_u128(2)])
    );
    assert_eq!(tracker.fields_read(query(revision)), Some(vec![Uuid::from_u128(1)]));
    assert_eq!(tracker.fields_read(query(revision + 1)), None, "a revision was missed");
}

#[test]
fn a_diff_from_candidates_sends_only_those_that_differ() {
    let (mut tracker, mut mirror) = synced(vec![node(1, "a", 1), node(2, "b", 1), node(3, "c", 1)]);

    let gone = [3, 9].map(Uuid::from_u128).to_vec();
    let diff = tracker.diff_changed(query(1), vec![node(1, "a", 5), node(2, "moved", 1)], gone, None);

    assert!(!diff.reset);
    assert_eq!(names(&diff.nodes), ["moved"], "a field of an outline does not travel");
    assert_eq!(
        diff.removed,
        [Uuid::from_u128(3)],
        "a node that was never sent does not leave"
    );
    assert!(mirror.apply(diff));
    assert_eq!(names(mirror.nodes()), ["a", "moved"]);

    let settled = tracker.diff_changed(query(2), vec![node(1, "a", 6)], Vec::new(), None);
    assert!(settled.is_empty());
    assert_eq!(settled.revision, 2);
}
