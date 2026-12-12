use acacia_ecs::Name;

use super::*;

#[derive(Clone, Debug, PartialEq, acacia_ecs::Component)]
struct RuntimeValue(f32);

#[derive(acacia_ecs::Component)]
#[component(clone = never)]
struct NotClonable(String);

struct Tree {
    world: World,
    parent: Entity,
    root: Entity,
    child: Entity,
}

impl Tree {
    fn new() -> Self {
        let mut world = World::new();
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        Name::register(&mut world);
        world.register_component::<RuntimeValue>("RuntimeValue");
        let parent = world.spawn();
        let root = world.spawn();
        let child = world.spawn();
        for (entity, name, value) in [(parent, "Parent", 0.0), (root, "Root", 1.25), (child, "Child", 9.5)] {
            world.add_component(entity, Name::new(name));
            world.add_component(entity, RuntimeValue(value));
            world.assign_id(entity);
        }
        world.set_parent(root, parent);
        world.set_parent(child, root);
        Self {
            world,
            parent,
            root,
            child,
        }
    }

    fn id(&self, entity: Entity) -> Uuid {
        self.world.get_entity_id(entity).unwrap()
    }
}

#[test]
fn duplicate_keeps_runtime_data_parent_and_children_with_fresh_ids() {
    let mut tree = Tree::new();
    tree.world.get_component_mut::<RuntimeValue>(tree.root).unwrap().0 = 17.0;
    tree.world.get_component_mut::<RuntimeValue>(tree.child).unwrap().0 = 23.0;
    tree.world.get_component_mut::<Name>(tree.root).unwrap().0 = "Runtime Root".to_string();
    let root = tree.id(tree.root);
    let child = tree.id(tree.child);
    let copies = duplicate(&mut tree.world, &[child, root, root]).unwrap();
    assert_eq!(
        copies.len(),
        1,
        "a selected descendant is copied with its ancestor once"
    );
    assert_ne!(copies[0], root);
    let copy = tree.world.lookup_by_id(copies[0]).unwrap();
    assert_eq!(tree.world.get_component::<Parent>(copy).unwrap().0, tree.parent);
    assert_eq!(tree.world.get_component::<Name>(copy).unwrap().as_str(), "Runtime Root");
    assert_eq!(tree.world.get_component::<RuntimeValue>(copy).unwrap().0, 17.0);
    let children = tree.world.get_component::<Children>(copy).unwrap().0.clone();
    assert_eq!(children.len(), 1);
    let copied_child = children[0];
    assert_ne!(tree.world.get_entity_id(copied_child), Some(child));
    let copied_child_id = tree
        .world
        .get_entity_id(copied_child)
        .expect("copied children have identities");
    assert_eq!(tree.world.lookup_by_id(copied_child_id), Some(copied_child));
    assert_eq!(tree.world.get_component::<Parent>(copied_child).unwrap().0, copy);
    assert_eq!(tree.world.get_component::<RuntimeValue>(copied_child).unwrap().0, 23.0);
    assert!(tree.world.is_alive(tree.root) && tree.world.is_alive(tree.child));
}

#[test]
fn delete_validates_the_batch_then_removes_the_subtree_once() {
    let mut tree = Tree::new();
    let root = tree.id(tree.root);
    let child = tree.id(tree.child);
    assert!(delete(&mut tree.world, &[root, Uuid::new_v4()]).is_err());
    assert!(tree.world.is_alive(tree.root) && tree.world.is_alive(tree.child));
    delete(&mut tree.world, &[child, root, root]).unwrap();
    assert!(!tree.world.is_alive(tree.root) && !tree.world.is_alive(tree.child));
    assert!(tree.world.is_alive(tree.parent));
    assert!(tree.world.lookup_by_id(root).is_none());
    assert!(tree.world.lookup_by_id(child).is_none());
    let children = tree.world.get_component::<Children>(tree.parent);
    if let Some(children) = children {
        assert!(children.0.is_empty());
    }
}

/// A duplicate of a node a script loaded in play belongs to the same loaded
/// file, so unloading the file takes the duplicate with it.
#[test]
fn duplicate_keeps_the_loaded_owner() {
    use acacia_node::LoadedNodeOwner;

    let mut tree = Tree::new();
    let file = Uuid::new_v4();
    tree.world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");
    for entity in [tree.root, tree.child] {
        tree.world.add_component(entity, LoadedNodeOwner(file));
    }
    let root = tree.id(tree.root);
    let copy = duplicate(&mut tree.world, &[root]).unwrap()[0];
    let copy = tree.world.lookup_by_id(copy).unwrap();
    let copied_child = tree.world.get_component::<Children>(copy).unwrap().0[0];
    for entity in [copy, copied_child] {
        let owner = tree.world.get_component::<LoadedNodeOwner>(entity).map(|owner| owner.0);
        assert_eq!(owner, Some(file));
    }
}

#[test]
fn duplicate_rejects_missing_ids_and_refused_copies_before_creating_any() {
    let mut tree = Tree::new();
    let root = tree.id(tree.root);
    let extra = tree.world.spawn();
    tree.world.add_component(extra, Name::new("Other root"));
    let extra_id = tree.world.assign_id(extra);
    tree.world.register_component::<NotClonable>("NotClonable");
    tree.world.add_component(tree.child, NotClonable("kept".to_string()));
    let count = tree.world.entities().count();
    assert!(duplicate(&mut tree.world, &[root, Uuid::new_v4()]).is_err());
    let error = duplicate(&mut tree.world, &[extra_id, root]).unwrap_err();
    assert!(error.to_string().contains("refuses to be copied"), "{error}");
    assert_eq!(tree.world.entities().count(), count);
    assert_eq!(
        tree.world.get_component::<NotClonable>(tree.child).unwrap().0.as_str(),
        "kept"
    );
}

#[test]
fn hierarchy_backend_methods_require_an_active_session() {
    use acacia_editor_play::PlayModeBackend;
    let mut backend = crate::RuntimePlayBackend::new(&[]);
    assert!(matches!(backend.delete_nodes(&[]), Err(PlayError::NotActive)));
    assert!(matches!(backend.duplicate_nodes(&[]), Err(PlayError::NotActive)));
}

#[test]
fn backend_duplicates_and_deletes_a_node_loaded_after_entering_play() {
    use acacia_editor_play::{PlayModeBackend, backend_contract::minimal_world};
    use acacia_node::load_node_file_into_world;

    let project = crate::test_support::TestProjectDir::new();
    let mut backend = crate::RuntimePlayBackend::new(&[]);
    backend.enter(&minimal_world(), project.path()).unwrap();
    let mut spawned = minimal_world();
    spawned.header.id = Uuid::new_v4();
    spawned.nodes[0].id = Uuid::new_v4();
    spawned.nodes[0].name = "Spawned".into();
    let original = spawned.nodes[0].id;
    let loaded = load_node_file_into_world(&mut backend.session.as_mut().unwrap().app.world, &spawned).unwrap();
    assert_eq!(loaded.all_entities.len(), 1);
    assert_eq!(backend.snapshot().unwrap().nodes.len(), 2);

    let copies = backend.duplicate_nodes(&[original]).unwrap();
    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0], original);
    let snapshot = backend.snapshot().unwrap();
    assert_eq!(snapshot.nodes.len(), 3);
    assert_eq!(
        snapshot
            .nodes
            .iter()
            .find(|node| node.id == copies[0])
            .unwrap()
            .name
            .as_ref(),
        "Spawned"
    );
    backend.delete_nodes(&[original]).unwrap();
    let snapshot = backend.snapshot().unwrap();
    assert_eq!(snapshot.nodes.len(), 2);
    assert!(!snapshot.nodes.iter().any(|node| node.id == original));
    assert!(snapshot.nodes.iter().any(|node| node.id == copies[0]));
    backend.delete_nodes(&copies).unwrap();
    assert_eq!(backend.snapshot().unwrap().nodes.len(), 1);
    backend.exit().unwrap();
}
#[test]
fn duplicate_preserves_both_transform_dimensions() {
    use acacia_ecs::{LocalTransform2D, LocalTransform3D};
    for two_dimensional in [true, false] {
        let mut tree = Tree::new();
        if two_dimensional {
            tree.world.register_component::<LocalTransform2D>("LocalTransform2D");
            tree.world.add_component(
                tree.root,
                LocalTransform2D {
                    position: glam::Vec2::new(3.0, 4.0),
                    ..LocalTransform2D::identity()
                },
            );
        } else {
            tree.world.register_component::<LocalTransform3D>("LocalTransform3D");
            tree.world.add_component(
                tree.root,
                LocalTransform3D {
                    position: glam::Vec3::new(3.0, 4.0, 5.0),
                    ..LocalTransform3D::identity()
                },
            );
        }
        let id = tree.id(tree.root);
        let copy = duplicate(&mut tree.world, &[id]).unwrap()[0];
        let copy = tree.world.lookup_by_id(copy).unwrap();
        if two_dimensional {
            assert_eq!(
                tree.world.get_component::<LocalTransform2D>(copy).unwrap().position,
                glam::Vec2::new(3.0, 4.0)
            );
        } else {
            assert_eq!(
                tree.world.get_component::<LocalTransform3D>(copy).unwrap().position,
                glam::Vec3::new(3.0, 4.0, 5.0)
            );
        }
    }
}
