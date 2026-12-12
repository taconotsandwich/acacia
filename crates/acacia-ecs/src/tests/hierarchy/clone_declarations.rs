use super::*;
use crate::component::{ComponentClone, MapEntities};
use crate::world_access::WorldAccess;
use acacia_core::CloneBehavior;

#[derive(Debug, Clone, PartialEq, crate::Component)]
struct Label(&'static str);

#[derive(Debug, PartialEq, crate::Component)]
#[component(clone = skip)]
struct RuntimeCache(u32);

#[derive(Debug, PartialEq, crate::Component)]
#[component(clone = skip_entity)]
struct GeneratedChild {
    owner: Entity,
}

#[derive(Debug, PartialEq, crate::Component)]
#[component(clone = never)]
struct Lease(u32);

#[derive(Debug, Clone, PartialEq, crate::Component)]
struct Link {
    #[entities]
    target: Entity,
    #[entities]
    others: Vec<Entity>,
    weight: u32,
}

/// A nested value that holds an entity, mapped by hand.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bone {
    body: Entity,
    length: u32,
}

impl MapEntities for Bone {
    fn map_entities(&mut self, map: &dyn Fn(Entity) -> Entity) {
        self.body.map_entities(map);
    }
}

#[derive(Debug, Clone, PartialEq, crate::Component)]
struct Rig {
    #[entities]
    bones: Vec<Bone>,
    #[entities]
    anchor: Option<Entity>,
}

/// A hand-written component that redirects its own entity.
#[derive(Debug, Clone, PartialEq)]
struct HandLink(Entity);

impl crate::Component for HandLink {
    const CLONE: ComponentClone<Self> = ComponentClone::copy_mapping_entities();

    fn name() -> &'static str {
        "HandLink"
    }
}

impl MapEntities for HandLink {
    fn map_entities(&mut self, map: &dyn Fn(Entity) -> Entity) {
        self.0.map_entities(map);
    }
}

fn clone_behavior<T: 'static>(world: &World) -> CloneBehavior {
    world
        .component_registry()
        .get(ComponentTypeId::of::<T>())
        .expect("registered component")
        .clone_behavior
}

fn only_child(world: &World, parent: Entity) -> Entity {
    let children = world.get_component::<Children>(parent).expect("parent has children");
    assert_eq!(children.0.len(), 1);
    children.0[0]
}

#[test]
fn every_typed_registration_records_the_declared_clone_behaviour() {
    let mut world = setup_world();
    world.register_component::<Label>("Label");
    world.register_component::<RuntimeCache>("RuntimeCache");
    world
        .component_registry_mut()
        .register::<GeneratedChild>("GeneratedChild");
    world.component_registry_mut().get_or_register::<Lease>("Lease");
    let entity = world.spawn();
    world.insert(
        entity,
        Link {
            target: entity,
            others: Vec::new(),
            weight: 0,
        },
    );

    assert_eq!(clone_behavior::<Label>(&world), CloneBehavior::Copy);
    assert_eq!(clone_behavior::<Link>(&world), CloneBehavior::Copy);
    assert_eq!(clone_behavior::<RuntimeCache>(&world), CloneBehavior::Skip);
    assert_eq!(clone_behavior::<GeneratedChild>(&world), CloneBehavior::SkipEntity);
    assert_eq!(clone_behavior::<Lease>(&world), CloneBehavior::Never);
    assert_eq!(clone_behavior::<Parent>(&world), CloneBehavior::Skip);
    assert_eq!(clone_behavior::<Children>(&world), CloneBehavior::Skip);
}

#[test]
fn a_skipped_component_is_left_off_the_copy() {
    let mut world = setup_world();
    let root = world.spawn();
    world.insert(root, Label("root"));
    world.insert(root, RuntimeCache(1));
    let child = world.spawn();
    world.insert(child, RuntimeCache(2));
    world.set_parent(child, root);

    assert_eq!(world.recursive_clone_blocker(root), None);
    let copy = world.clone_entity_recursive(root, None).expect("live root clones");
    let child_copy = only_child(&world, copy);

    assert_eq!(world.get::<Label>(copy).as_deref(), Some(&Label("root")));
    assert!(world.get::<RuntimeCache>(copy).is_none());
    assert!(world.get::<RuntimeCache>(child_copy).is_none());
    assert_eq!(world.get::<RuntimeCache>(root).as_deref(), Some(&RuntimeCache(1)));
    assert_eq!(world.get::<RuntimeCache>(child).as_deref(), Some(&RuntimeCache(2)));
}

#[test]
fn an_ancestor_s_copy_leaves_out_a_skip_entity_child_with_its_subtree() {
    let mut world = setup_world();
    let root = world.spawn();
    let kept = world.spawn();
    world.insert(kept, Label("kept"));
    world.set_parent(kept, root);
    let generated = world.spawn();
    world.insert(generated, GeneratedChild { owner: root });
    world.set_parent(generated, root);
    let generated_leaf = world.spawn();
    world.insert(generated_leaf, Lease(1));
    world.set_parent(generated_leaf, generated);

    assert_eq!(world.recursive_clone_blocker(root), None);
    assert_eq!(WorldAccess::from_shared(&world).recursive_clone_blocker(root), None);
    let alive = world.alive_count();
    let copy = world.clone_entity_recursive(root, None).expect("live root clones");

    let kept_copy = only_child(&world, copy);
    assert_eq!(world.get::<Label>(kept_copy).as_deref(), Some(&Label("kept")));
    assert_eq!(world.alive_count(), alive + 2);
    assert_eq!(world.get::<Children>(root).unwrap().0.len(), 2);
}

#[test]
fn cloning_a_skip_entity_entity_itself_is_refused() {
    let mut world = setup_world();
    let owner = world.spawn();
    let generated = world.spawn();
    world.insert(generated, GeneratedChild { owner });
    world.set_parent(generated, owner);

    let expected = Some(RecursiveCloneBlocker {
        entity: generated,
        component_name: "GeneratedChild",
    });
    assert_eq!(world.recursive_clone_blocker(generated), expected);
    assert_eq!(
        WorldAccess::from_shared(&world).recursive_clone_blocker(generated),
        expected
    );
}

#[test]
fn a_never_component_anywhere_in_the_subtree_refuses_the_clone() {
    let mut world = setup_world();
    let root = world.spawn();
    world.insert(root, RuntimeCache(0));
    let child = world.spawn();
    world.set_parent(child, root);
    let leaf = world.spawn();
    world.insert(leaf, Lease(7));
    world.set_parent(leaf, child);

    let blocker = world.recursive_clone_blocker(root).expect("the lease refuses");
    assert_eq!(
        blocker,
        RecursiveCloneBlocker {
            entity: leaf,
            component_name: "Lease",
        }
    );
    assert_eq!(
        WorldAccess::from_shared(&world).recursive_clone_blocker(root),
        Some(blocker)
    );
    assert_eq!(
        blocker.to_string(),
        alloc::format!("component 'Lease' on entity {leaf:?} refuses to be copied")
    );
}

#[test]
#[should_panic(expected = "cannot clone component 'Lease': its type refuses to be copied")]
fn an_unchecked_clone_of_a_never_component_panics() {
    let mut world = setup_world();
    let root = world.spawn();
    world.insert(root, Lease(7));

    let _ = world.clone_entity_recursive(root, None);
}

#[test]
fn marked_entities_inside_the_subtree_follow_the_copy_and_the_rest_stay() {
    let mut world = setup_world();
    let outside = world.spawn();
    let root = world.spawn();
    let first = world.spawn();
    let second = world.spawn();
    world.set_parent(first, root);
    world.set_parent(second, first);
    world.insert(
        root,
        Link {
            target: second,
            others: vec![outside, root],
            weight: 1,
        },
    );
    world.insert(
        first,
        Link {
            target: outside,
            others: vec![second, first, root],
            weight: 2,
        },
    );

    let root_copy = world.clone_entity_recursive(root, None).expect("live root clones");
    let first_copy = only_child(&world, root_copy);
    let second_copy = only_child(&world, first_copy);

    assert_eq!(
        world.get::<Link>(root_copy).as_deref(),
        Some(&Link {
            target: second_copy,
            others: vec![outside, root_copy],
            weight: 1,
        })
    );
    assert_eq!(
        world.get::<Link>(first_copy).as_deref(),
        Some(&Link {
            target: outside,
            others: vec![second_copy, first_copy, root_copy],
            weight: 2,
        })
    );
    assert_eq!(
        world.get::<Link>(first).as_deref(),
        Some(&Link {
            target: outside,
            others: vec![second, first, root],
            weight: 2,
        })
    );
}

#[test]
fn nested_and_hand_written_entity_holders_follow_the_copy() {
    let mut world = setup_world();
    let outside = world.spawn();
    let root = world.spawn();
    let body = world.spawn();
    world.set_parent(body, root);
    world.insert(
        root,
        Rig {
            bones: vec![
                Bone { body, length: 3 },
                Bone {
                    body: outside,
                    length: 4,
                },
            ],
            anchor: Some(body),
        },
    );
    world.insert(body, HandLink(root));

    let root_copy = world.clone_entity_recursive(root, None).expect("live root clones");
    let body_copy = only_child(&world, root_copy);

    assert_eq!(
        world.get::<Rig>(root_copy).as_deref(),
        Some(&Rig {
            bones: vec![
                Bone {
                    body: body_copy,
                    length: 3
                },
                Bone {
                    body: outside,
                    length: 4
                }
            ],
            anchor: Some(body_copy),
        })
    );
    assert_eq!(world.get::<HandLink>(body_copy).as_deref(), Some(&HandLink(root_copy)));
}

#[test]
fn the_extra_instances_of_a_copy_follow_it_too() {
    let mut world = setup_world();
    world.register_component::<Link>("Link");
    let root = world.spawn();
    let child = world.spawn();
    world.set_parent(child, root);
    for weight in 0..3 {
        world.add_instance(
            child,
            Link {
                target: root,
                others: vec![child],
                weight,
            },
        );
    }

    let root_copy = world.clone_entity_recursive(root, None).expect("live root clones");
    let child_copy = only_child(&world, root_copy);

    let mut copies = Vec::new();
    world.for_each_instance_of::<Link>(child_copy, |link| copies.push(link.clone()));
    let expected: Vec<Link> = (0..3)
        .map(|weight| Link {
            target: root_copy,
            others: vec![child_copy],
            weight,
        })
        .collect();
    assert_eq!(copies, expected);
}

#[test]
fn a_clone_into_a_reserved_root_redirects_entities_to_that_root() {
    let mut world = setup_world();
    let prototype = world.spawn();
    let child = world.spawn();
    world.set_parent(child, prototype);
    world.insert(child, HandLink(prototype));

    let reserved = world.reserve_entity();
    let root = world
        .clone_entity_recursive_into(prototype, reserved)
        .expect("clone into the reserved root");
    let child_copy = only_child(&world, root);

    assert_eq!(world.get::<HandLink>(child_copy).as_deref(), Some(&HandLink(reserved)));
    assert_eq!(world.get::<HandLink>(child).as_deref(), Some(&HandLink(prototype)));
}

#[test]
#[should_panic(expected = "World::snapshot cannot copy component 'RuntimeCache': its clone behaviour is Skip")]
fn a_snapshot_refuses_a_component_it_cannot_copy() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.insert(entity, Label("kept"));
    world.insert(entity, RuntimeCache(3));

    let _ = world.snapshot();
}

#[test]
fn a_snapshot_copies_every_copied_component() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.insert(
        entity,
        Link {
            target: entity,
            others: Vec::new(),
            weight: 5,
        },
    );

    let snapshot = world.snapshot();

    assert_eq!(snapshot.get::<Link>(entity).unwrap().weight, 5);
}
