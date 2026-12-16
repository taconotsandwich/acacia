use acacia_ecs::{Children, Parent, World};
use glam::Vec3;

use super::*;
use crate::ragdoll::RagdollBoneBinding;

fn world() -> World {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world
}

fn children(world: &World, parent: Entity) -> Vec<Entity> {
    world.get::<Children>(parent).expect("parent has children").0.to_vec()
}

fn socket(skeleton_entity: Entity) -> SocketAttachment {
    SocketAttachment {
        skeleton_entity,
        bone_index: 2,
        local_offset: BoneTransform {
            translation: Vec3::X,
            ..BoneTransform::IDENTITY
        },
    }
}

#[test]
fn a_socketed_weapon_inside_a_cloned_character_follows_the_copy_s_skeleton() {
    let mut world = world();
    let character = world.spawn();
    let skeleton = world.spawn();
    world.set_parent(skeleton, character);
    let weapon = world.spawn();
    world.set_parent(weapon, character);
    world.insert(weapon, socket(skeleton));

    let copy = world
        .clone_entity_recursive(character, None)
        .expect("live character clones");

    let [skeleton_copy, weapon_copy] = children(&world, copy)[..] else {
        panic!("the copy has the skeleton and the weapon");
    };
    let attachment = world
        .get::<SocketAttachment>(weapon_copy)
        .expect("the weapon copy is socketed");
    assert_eq!(attachment.skeleton_entity, skeleton_copy);
    assert_eq!(attachment.bone_index, 2);
    assert_eq!(attachment.local_offset.translation, Vec3::X);
    assert_eq!(world.get::<SocketAttachment>(weapon).unwrap().skeleton_entity, skeleton);
}

#[test]
fn a_cloned_weapon_stays_on_a_skeleton_the_clone_did_not_copy() {
    let mut world = world();
    let skeleton = world.spawn();
    let weapon = world.spawn();
    world.insert(weapon, socket(skeleton));

    let copy = world.clone_entity_recursive(weapon, None).expect("live weapon clones");

    assert_eq!(world.get::<SocketAttachment>(copy).unwrap().skeleton_entity, skeleton);
}

#[test]
fn a_cloned_ragdoll_drives_the_copies_of_its_own_bodies() {
    let mut world = world();
    let outside = world.spawn();
    let character = world.spawn();
    let body = world.spawn();
    world.set_parent(body, character);
    let bone = |bone_index, body| RagdollBoneBinding {
        bone_index,
        body,
        body_from_bone: BoneTransform::IDENTITY,
        physics_weight: 1.0,
    };
    world.insert(
        character,
        RagdollMapping {
            bones: vec![bone(0, body), bone(1, outside)],
        },
    );

    let copy = world
        .clone_entity_recursive(character, None)
        .expect("live character clones");

    let [body_copy] = children(&world, copy)[..] else {
        panic!("the copy has the body");
    };
    let mapping = world.get::<RagdollMapping>(copy).expect("the copy keeps its ragdoll");
    assert_eq!(mapping.bones, vec![bone(0, body_copy), bone(1, outside)]);
    assert_eq!(
        world.get::<RagdollMapping>(character).unwrap().bones,
        vec![bone(0, body), bone(1, outside)]
    );
}
