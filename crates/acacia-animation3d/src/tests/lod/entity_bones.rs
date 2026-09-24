use super::scene::{Scene, loaded_graph};
use super::*;
use crate::ragdoll::{RagdollBone, RagdollMapping};

fn socket(skeleton_entity: Entity, bone_index: u16) -> SocketAttachment {
    SocketAttachment {
        skeleton_entity,
        bone_index,
        local_offset: BoneTransform::IDENTITY,
    }
}

#[test]
fn socket_and_ragdoll_bones_are_kept_for_their_entity_only() {
    let skeleton = skeleton();
    let id = AssetId::new();
    let mut scene = Scene::new(server(&skeleton, id));
    let clip = crate::test_assets::load(scene.server(), AssetId::new(), &clip(id, 0.0));
    let graph = loaded_graph(graph(id, clip.id()));
    // Level 1 requires only the head.
    let [socketed, ragdoll, plain, other, outside] = [(); 5].map(|()| scene.spawn(&graph, id, 1));
    let world = &mut scene.app.world;
    let attachment = world.spawn();
    world.insert(attachment, socket(socketed, 4));
    let stray = world.spawn();
    world.insert(stray, socket(outside, 9));
    let body = world.spawn();
    world.insert(
        ragdoll,
        RagdollMapping {
            bones: vec![RagdollBone {
                bone_index: 2,
                body,
                body_from_bone: BoneTransform::IDENTITY,
                physics_weight: 1.0,
            }],
        },
    );
    scene.run();
    let finger = scene
        .app
        .world
        .get::<PoseOutput>(socketed)
        .unwrap()
        .local_transforms[4];
    assert_eq!(finger.translation.x, 4.125);
    assert_eq!(scene.bones(socketed), [0, 1, 2, 3, 4]);
    assert_eq!(scene.bones(ragdoll), [0, 1, 2, 3]);
    assert_eq!(scene.bones(plain), [0, 1, 3]);
    for entity in [other, outside] {
        assert!(Arc::ptr_eq(&scene.binding(entity), &scene.binding(plain)));
    }
    assert_eq!(scene.bindings(), 3);
    assert!(
        scene
            .app
            .world
            .remove_component::<SocketAttachment>(attachment)
    );
    scene.run();
    assert!(Arc::ptr_eq(&scene.binding(socketed), &scene.binding(plain)));
    assert_eq!(scene.bindings(), 2);
}

#[test]
fn full_detail_shares_one_binding_whatever_the_entity_bones() {
    let skeleton = skeleton();
    let id = AssetId::new();
    let mut scene = Scene::new(server(&skeleton, id));
    let clip = crate::test_assets::load(scene.server(), AssetId::new(), &clip(id, 0.0));
    let graph = loaded_graph(graph(id, clip.id()));
    let [socketed, plain] = [(); 2].map(|()| scene.spawn(&graph, id, 0));
    let world = &mut scene.app.world;
    let attachment = world.spawn();
    world.insert(attachment, socket(socketed, 4));
    scene.run();
    let binding = scene.binding(plain);
    assert!(Arc::ptr_eq(&scene.binding(socketed), &binding));
    let binding = binding.as_ref().as_ref().unwrap();
    assert!(binding.lod.is_none());
    assert_eq!(binding.bones, [0, 1, 2, 3, 4]);
    assert_eq!(scene.bindings(), 1);
}
