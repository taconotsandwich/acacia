use acacia_core::{Entity, Vector3};
use acacia_ecs::{Children, Parent, World};

use crate::engine::CheckJointKind;
use crate::{CharacterController, CollisionFlags, Joint, JointError, update_character_controller_state};

/// A joint kind for the generic joint, as a dimension crate supplies one.
#[derive(Clone, Debug, Default, PartialEq)]
struct Hinge {
    axis: Vector3,
}

impl CheckJointKind for Hinge {
    fn check_kind(&self) -> Result<(), JointError> {
        Ok(())
    }
}

/// A controller that stands on `ground`.
fn standing_on(ground: Entity) -> CharacterController<Vector3> {
    let mut controller = CharacterController::default();
    update_character_controller_state(
        &mut controller,
        Vector3::ZERO,
        Vector3::ZERO,
        CollisionFlags::BELOW,
        Some(ground),
        Vector3::UNIT_Y,
    );
    controller
}

fn world() -> World {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world
}

fn children(world: &World, parent: Entity) -> Vec<Entity> {
    world.get::<Children>(parent).expect("parent has children").0.to_vec()
}

fn joint(body_a: Entity, body_b: Entity) -> Joint<Vector3, Hinge> {
    Joint::default()
        .with_body_a(body_a)
        .with_body_b(body_b)
        .with_kind(Hinge { axis: Vector3::UNIT_Z })
        .unwrap()
        .with_anchor_a(Vector3::UNIT_X)
        .unwrap()
        .with_anchor_b(-Vector3::UNIT_X)
        .unwrap()
        .with_break_force(Some(10.0))
        .unwrap()
}

#[test]
fn a_joint_between_two_bodies_of_a_cloned_subtree_joins_the_copies() {
    let mut world = world();
    let rig = world.spawn();
    let first = world.spawn();
    world.set_parent(first, rig);
    let second = world.spawn();
    world.set_parent(second, rig);
    world.insert(rig, joint(first, second));

    let copy = world.clone_entity_recursive(rig, None).expect("live rig clones");

    let [first_copy, second_copy] = children(&world, copy)[..] else {
        panic!("the copy has both bodies");
    };
    assert_eq!(
        world.get::<Joint<Vector3, Hinge>>(copy).as_deref(),
        Some(&joint(first_copy, second_copy))
    );
    assert_eq!(
        world.get::<Joint<Vector3, Hinge>>(rig).as_deref(),
        Some(&joint(first, second))
    );
}

#[test]
fn a_joint_to_a_body_outside_the_clone_stays_joined_to_it() {
    let mut world = world();
    let anchor = world.spawn();
    let door = world.spawn();
    world.insert(door, joint(door, anchor));

    let copy = world.clone_entity_recursive(door, None).expect("live door clones");

    assert_eq!(
        world.get::<Joint<Vector3, Hinge>>(copy).as_deref(),
        Some(&joint(copy, anchor))
    );
}

#[test]
fn a_cloned_character_stands_on_the_copy_of_ground_the_clone_copied() {
    let mut world = world();
    let platform = world.spawn();
    let character = world.spawn();
    world.set_parent(character, platform);
    let outside_ground = world.spawn();
    world.insert(character, standing_on(platform));
    let lone = world.spawn();
    world.insert(lone, standing_on(outside_ground));

    let platform_copy = world
        .clone_entity_recursive(platform, None)
        .expect("live platform clones");
    let lone_copy = world.clone_entity_recursive(lone, None).expect("live character clones");

    let [character_copy] = children(&world, platform_copy)[..] else {
        panic!("the copy has the character");
    };
    let ground = |entity| {
        world
            .get::<CharacterController<Vector3>>(entity)
            .unwrap()
            .ground_entity()
    };
    assert_eq!(ground(character_copy), Some(platform_copy));
    assert_eq!(ground(character), Some(platform));
    assert_eq!(ground(lone_copy), Some(outside_ground));
}
