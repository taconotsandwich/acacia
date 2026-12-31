use super::*;
use acacia_node::{NodeData, NodeHeader};

fn key(tile: u64) -> SceneTileKey {
    SceneTileKey {
        tile,
        scene: AssetId::from_stable_name("key scene"),
    }
}

fn entity(world: &mut World) -> Entity {
    world.spawn()
}

#[test]
fn a_new_record_asks_for_a_pass_over_every_cell_and_a_clone_holds_no_instance() {
    let mut world = World::new();
    let live = entity(&mut world);
    let mut instances = SceneTileInstances::<i32>::default();
    assert_eq!(instances.edits(), &SceneTileEdits::All);
    assert!(!instances.is_settled());

    instances.clear_edits();
    assert!(instances.is_settled());
    instances.reconcile(1, Some(key(1)), &mut Vec::new());
    assert!(instances.settle(1, key(1), Some(live)));
    assert!(instances.is_settled());

    let copy = instances.clone();
    assert_eq!(copy.instance_at(1), None);
    assert_eq!(copy.instances(), Vec::<Entity>::new());
    assert_eq!(copy.edits(), &SceneTileEdits::All);
    assert_eq!(instances.instance_at(1), Some(live));
}

#[test]
fn touched_cells_are_listed_until_there_are_too_many() {
    let mut instances = SceneTileInstances::<i32>::default();
    instances.clear_edits();
    instances.touch(4);
    instances.touch(9);
    assert_eq!(instances.edits(), &SceneTileEdits::Cells(vec![4, 9]));
    assert!(!instances.is_settled());

    instances.clear_edits();
    for cell in 0..MAX_TOUCHED_CELLS as i32 {
        instances.touch(cell);
    }
    assert!(matches!(instances.edits(), SceneTileEdits::Cells(cells) if cells.len() == MAX_TOUCHED_CELLS));
    instances.touch(-1);
    assert_eq!(instances.edits(), &SceneTileEdits::All);
    instances.touch(-2);
    assert_eq!(instances.edits(), &SceneTileEdits::All);

    instances.clear_edits();
    instances.touch_all();
    assert_eq!(instances.edits(), &SceneTileEdits::All);
}

#[test]
fn a_cell_waits_then_holds_its_instance_and_keeps_it_while_its_key_stays() {
    let mut world = World::new();
    let live = entity(&mut world);
    let mut instances = SceneTileInstances::<i32>::default();
    instances.clear_edits();
    let mut retired = Vec::new();

    instances.reconcile(3, Some(key(1)), &mut retired);
    assert!(instances.has_waiting());
    assert!(!instances.is_settled());
    assert_eq!(instances.waiting(), vec![(3, key(1))]);
    assert_eq!(instances.instance_at(3), None);

    assert!(instances.settle(3, key(1), Some(live)));
    assert!(!instances.has_waiting());
    assert_eq!(instances.instance_at(3), Some(live));
    assert_eq!(instances.instances(), vec![live]);

    instances.reconcile(3, Some(key(1)), &mut retired);
    assert_eq!(instances.instance_at(3), Some(live));
    assert!(!instances.has_waiting());
    assert!(retired.is_empty());
}

#[test]
fn a_changed_or_erased_cell_retires_its_instance() {
    let mut world = World::new();
    let first = entity(&mut world);
    let second = entity(&mut world);
    let mut instances = SceneTileInstances::<i32>::default();
    let mut retired = Vec::new();
    instances.reconcile(3, Some(key(1)), &mut retired);
    instances.settle(3, key(1), Some(first));

    instances.reconcile(3, Some(key(2)), &mut retired);
    assert_eq!(retired, vec![first]);
    assert_eq!(instances.instance_at(3), None);
    assert_eq!(instances.waiting(), vec![(3, key(2))]);
    instances.settle(3, key(2), Some(second));

    retired.clear();
    instances.reconcile(3, None, &mut retired);
    assert_eq!(retired, vec![second]);
    assert_eq!(instances.instance_at(3), None);
    assert!(instances.instances().is_empty());

    instances.reconcile(5, Some(key(1)), &mut retired);
    instances.reconcile(5, None, &mut retired);
    assert!(!instances.has_waiting());
    assert!(instances.waiting().is_empty());
}

#[test]
fn settling_answers_only_the_wait_it_was_made_for() {
    let mut world = World::new();
    let late = entity(&mut world);
    let mut instances = SceneTileInstances::<i32>::default();
    let mut retired = Vec::new();
    instances.reconcile(3, Some(key(1)), &mut retired);
    instances.reconcile(3, Some(key(2)), &mut retired);

    assert!(!instances.settle(3, key(1), Some(late)));
    assert!(!instances.settle(4, key(2), Some(late)));
    assert_eq!(instances.instance_at(3), None);
    assert!(instances.has_waiting());

    assert!(instances.settle(3, key(2), None));
    assert!(!instances.has_waiting());
    assert_eq!(instances.instance_at(3), None);
    assert!(!instances.settle(3, key(2), Some(late)));
    instances.reconcile(3, Some(key(2)), &mut retired);
    assert!(!instances.has_waiting());
}

#[test]
fn a_destroyed_instance_is_forgotten_and_not_spawned_again_until_the_key_changes() {
    let mut world = World::new();
    let live = entity(&mut world);
    let other = entity(&mut world);
    let mut instances = SceneTileInstances::<i32>::default();
    let mut retired = Vec::new();
    instances.reconcile(3, Some(key(1)), &mut retired);
    instances.settle(3, key(1), Some(live));

    assert!(!instances.forget(3, other));
    assert!(!instances.forget(4, live));
    assert_eq!(instances.instance_at(3), Some(live));

    assert!(instances.forget(3, live));
    assert_eq!(instances.instance_at(3), None);
    assert!(instances.instances().is_empty());
    instances.reconcile(3, Some(key(1)), &mut retired);
    assert!(!instances.has_waiting());
    assert!(retired.is_empty());

    instances.reconcile(3, Some(key(2)), &mut retired);
    assert_eq!(instances.waiting(), vec![(3, key(2))]);
    assert!(retired.is_empty());
}

#[test]
fn retain_drops_the_cells_turned_down_and_retires_their_instances() {
    let mut world = World::new();
    let kept = entity(&mut world);
    let dropped = entity(&mut world);
    let mut instances = SceneTileInstances::<i32>::default();
    let mut retired = Vec::new();
    for cell in [1, 2, 3, 4] {
        instances.reconcile(cell, Some(key(1)), &mut retired);
    }
    instances.settle(1, key(1), Some(kept));
    instances.settle(2, key(1), Some(dropped));

    instances.retain(|cell| *cell == 1 || *cell == 3, &mut retired);

    assert_eq!(retired, vec![dropped]);
    assert_eq!(instances.instances(), vec![kept]);
    assert_eq!(instances.waiting(), vec![(3, key(1))]);
    instances.reconcile(2, Some(key(1)), &mut retired);
    assert_eq!(instances.waiting().len(), 2);
}

fn node(id: u128, parent: Option<u128>) -> NodeData {
    let parent = parent.map_or(String::new(), |parent| format!("parent = \"{}\"\n", uuid_text(parent)));
    toml::from_str(&format!(
        "id = \"{}\"\nname = \"Node\"\ndimension = \"general\"\n{parent}",
        uuid_text(id)
    ))
    .expect("node data")
}

fn uuid_text(value: u128) -> String {
    format!("{:08x}-0000-0000-0000-{:012x}", 0, value)
}

fn scene_file(nodes: Vec<NodeData>) -> NodeFile {
    let header: NodeHeader = toml::from_str(&format!(
        "id = \"{}\"\nname = \"Scene\"\nformat_version = {}\n",
        uuid_text(900),
        acacia_node::NODE_FILE_FORMAT
    ))
    .expect("node header");
    NodeFile { header, nodes }
}

fn node_world() -> World {
    let mut world = World::new();
    acacia_node::ensure_node_runtime(&mut world);
    world
}

fn scene() -> AssetId {
    AssetId::from_stable_name("scene")
}

#[test]
fn a_scene_tile_spawns_under_the_tilemap_as_one_marked_instance() {
    let mut world = node_world();
    let tilemap = world.spawn();
    let file = scene_file(vec![node(1, None), node(2, Some(1))]);

    let root = spawn_scene_tile(&mut world, tilemap, scene(), &file, None).expect("spawned");

    assert_eq!(
        world.get_component::<Parent>(root).map(|parent| parent.0),
        Some(tilemap)
    );
    let source = world
        .get_component::<NodeInstanceSource>(root)
        .expect("instance source");
    assert_eq!(source.asset_id, Some(scene()));
    assert_eq!(source.instance_root, root);
    drop(source);
    let descendants = world.collect_descendants(tilemap);
    assert_eq!(descendants.len(), 2);
    assert!(
        descendants
            .iter()
            .all(|entity| acacia_node::is_node_entity(&world, *entity))
    );
    assert!(world.get_resource::<NodeComponentRegistry>().is_some());
}

#[test]
fn a_scene_with_two_roots_is_refused_and_spawns_nothing() {
    let mut world = node_world();
    let tilemap = world.spawn();
    let file = scene_file(vec![node(1, None), node(2, None)]);

    let error = spawn_scene_tile(&mut world, tilemap, scene(), &file, None).expect_err("two roots");

    assert!(matches!(error, SceneTileError::Node(NodeError::InvalidRootCount(2))));
    assert!(world.collect_descendants(tilemap).is_empty());
    assert!(world.get_resource::<NodeComponentRegistry>().is_some());
}

#[test]
fn a_world_without_a_registry_refuses_the_spawn() {
    let mut world = World::new();
    let tilemap = world.spawn();
    let file = scene_file(vec![node(1, None)]);

    let error = spawn_scene_tile(&mut world, tilemap, scene(), &file, None).expect_err("no registry");

    assert!(matches!(error, SceneTileError::MissingRegistry));
}

#[test]
fn a_tilemap_inside_an_instance_of_the_scene_does_not_spawn_it_again() {
    let mut world = node_world();
    let outer = world.spawn();
    let file = scene_file(vec![node(1, None), node(2, Some(1))]);
    let root = spawn_scene_tile(&mut world, outer, scene(), &file, None).expect("outer instance");
    let inner_tilemap = world.collect_descendants(root)[0];
    let below = world.spawn();
    world.set_parent(below, inner_tilemap);

    for tilemap in [root, inner_tilemap, below] {
        let error = spawn_scene_tile(&mut world, tilemap, scene(), &file, None).expect_err("recursive");
        assert!(matches!(error, SceneTileError::Recursive));
    }
    assert_eq!(world.collect_descendants(outer).len(), 3);

    let other = AssetId::from_stable_name("other scene");
    spawn_scene_tile(&mut world, inner_tilemap, other, &file, None).expect("another scene spawns");
}
