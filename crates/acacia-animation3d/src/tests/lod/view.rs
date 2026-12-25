use super::scene::{Scene, loaded_graph};
use super::*;
use crate::components::AnimatorState;
use acacia_ecs::{FrameExecution, MutRef};
use acacia_loader::Handle;
use acacia_render3d::{LodIndex, VisibilityBitset3D};

/// A scene whose renderer output the tests write by hand, and a loaded graph
/// for animators of the `skeleton()` asset it returns.
fn view_scene() -> (Scene, Handle<AnimationGraph3D>, AssetId) {
    let skeleton = skeleton();
    let id = AssetId::new();
    let mut scene = Scene::new(server(&skeleton, id));
    scene.app.add_plugin(crate::AnimationPlugin3D);
    scene.app.add_resource(VisibilityBitset3D::new());
    let clip = crate::test_assets::load(&mut scene.server(), AssetId::new(), &clip(id, 0.0));
    let graph = loaded_graph(graph(id, clip.id()));
    (scene, graph, id)
}

/// Frames that update and render. The first after a spawn only renders the
/// new animator's hierarchy: the view reads it the frame after.
fn frames(scene: &mut Scene, count: usize) {
    for _ in 0..count {
        acacia_app::engine::TimeState::of_mut(&mut scene.app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(0.125);
        scene
            .app
            .schedule
            .run_frame(&mut scene.app.world, FrameExecution::UpdateAndRender);
    }
}

/// Marks `entity` as visible and drawn at render LOD `lod`.
fn vote(scene: &mut Scene, entity: Entity, lod: u8) {
    scene.app.world.insert(entity, LodIndex(lod));
    set_visible(scene, entity, true);
}

/// A visible mesh under `parent` drawn at render LOD `lod`.
fn mesh(scene: &mut Scene, parent: Entity, lod: u8) -> Entity {
    let entity = scene.app.world.spawn();
    scene.app.world.insert(entity, Parent(parent));
    vote(scene, entity, lod);
    entity
}

fn set_visible(scene: &mut Scene, entity: Entity, visible: bool) {
    scene
        .app
        .world
        .resource_mut::<VisibilityBitset3D>()
        .set(entity.index(), visible);
}

fn animator(scene: &mut Scene, entity: Entity) -> MutRef<'_, Animator3D> {
    scene.app.world.get_mut::<Animator3D>(entity).unwrap()
}

fn level(scene: &Scene, entity: Entity) -> (AnimationLodMode, u8) {
    let animator = scene.app.world.get::<Animator3D>(entity).unwrap();
    (animator.lod_mode, animator.lod_level)
}

fn capture(scene: &Scene, entity: Entity) -> Vec<u8> {
    let animator = scene.app.world.get::<Animator3D>(entity).unwrap();
    animator.capture_state().unwrap().to_bytes().unwrap()
}

fn restore(scene: &mut Scene, entity: Entity, bytes: &[u8]) {
    let state = AnimatorState::from_bytes(bytes).unwrap();
    animator(scene, entity).restore_state(&state).unwrap();
}

#[test]
fn view_selects_the_lowest_visible_render_lod_and_keeps_it_when_unseen() {
    let (mut scene, graph, skeleton) = view_scene();
    let entity = scene.spawn(&graph, skeleton, 0);
    let near = mesh(&mut scene, entity, 1);
    let far = mesh(&mut scene, entity, 3);
    frames(&mut scene, 2);
    assert_eq!(level(&scene, entity), (AnimationLodMode::View, 1));
    assert_eq!(scene.bones(entity), [0, 1, 3]);

    set_visible(&mut scene, near, false);
    frames(&mut scene, 1);
    assert_eq!(level(&scene, entity), (AnimationLodMode::View, 3));
    assert_eq!(scene.bones(entity), [0, 2, 4]);

    // Nothing drawn this animator: shadows and reflections keep its bones.
    set_visible(&mut scene, far, false);
    frames(&mut scene, 2);
    assert_eq!(level(&scene, entity), (AnimationLodMode::View, 3));
}

#[test]
fn meshes_vote_only_for_their_nearest_animator() {
    let (mut scene, graph, skeleton) = view_scene();
    let outer = scene.spawn(&graph, skeleton, 0);
    let inner = scene.spawn(&graph, skeleton, 0);
    scene.app.world.insert(inner, Parent(outer));
    // A skinned mesh on the outer animator itself.
    vote(&mut scene, outer, 2);
    mesh(&mut scene, inner, 1);
    // A visible part without LOD meshes: the renderer never gives it a LOD.
    let bare = scene.app.world.spawn();
    scene.app.world.insert(bare, Parent(outer));
    set_visible(&mut scene, bare, true);
    frames(&mut scene, 2);
    assert_eq!(level(&scene, outer), (AnimationLodMode::View, 2));
    assert_eq!(level(&scene, inner), (AnimationLodMode::View, 1));
}

#[test]
fn manual_level_ignores_the_view_and_survives_restore() {
    let (mut scene, graph, skeleton) = view_scene();
    let entity = scene.spawn(&graph, skeleton, 2);
    animator(&mut scene, entity).lod_mode = AnimationLodMode::Manual;
    mesh(&mut scene, entity, 1);
    frames(&mut scene, 2);
    assert_eq!(level(&scene, entity), (AnimationLodMode::Manual, 2));
    assert_eq!(scene.bones(entity), [0, 2, 4]);

    let saved = capture(&scene, entity);
    let mut changed = animator(&mut scene, entity);
    changed.lod_mode = AnimationLodMode::View;
    changed.lod_level = 0;
    restore(&mut scene, entity, &saved);
    assert_eq!(level(&scene, entity), (AnimationLodMode::Manual, 2));
    frames(&mut scene, 1);
    assert_eq!(level(&scene, entity), (AnimationLodMode::Manual, 2));
}

#[test]
fn restored_view_level_yields_to_the_next_view_update() {
    let (mut scene, graph, skeleton) = view_scene();
    let entity = scene.spawn(&graph, skeleton, 0);
    let voter = mesh(&mut scene, entity, 2);
    frames(&mut scene, 2);
    let saved = capture(&scene, entity);

    scene.app.world.insert(voter, LodIndex(1));
    frames(&mut scene, 1);
    assert_eq!(level(&scene, entity), (AnimationLodMode::View, 1));
    restore(&mut scene, entity, &saved);
    assert_eq!(level(&scene, entity), (AnimationLodMode::View, 2));
    frames(&mut scene, 1);
    assert_eq!(level(&scene, entity), (AnimationLodMode::View, 1));
    assert_eq!(scene.bones(entity), [0, 1, 3]);
}
