use super::*;
use acacia_animation_core::ParameterLayout;
use acacia_animation_core::engine::checkpoints::{capture_pending, restore_pending};
use acacia_animation_ffi::checkpoints::{
    acacia_animation_checkpoint_release, acacia_animation_checkpoint_restore, acacia_animation_checkpoint_status,
    install, is_live_handle,
};
use acacia_animation3d::components::{PoseOutput, SkeletonRef};
use acacia_animation3d::engine;
use acacia_animation3d::graph::node::GraphNode;
use acacia_animation3d::systems::AnimationSnapshot;
use acacia_animation3d::{AnimationRuntimePlugin, Animator3D, BoneTransform, Skeleton3D, SkinningData};
use acacia_app::App;
use acacia_core::{AssetId, Entity};
use acacia_ecs::{FrameExecution, Phase, World};
use acacia_loader::Handle;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::Arc;

/// Runs `call` with `world` bound, as a script call into the engine runs.
fn script<R>(world: &mut World, call: impl FnOnce() -> R) -> R {
    enter_world(world, |_| call()).expect("no world is bound")
}

fn scene() -> (App, Entity, Handle<Skeleton3D>) {
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(AnimationRuntimePlugin);
    install(&mut app);
    let skeleton = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&skeleton);
    assert!(acacia_loader::engine::handle_set_loaded(
        &skeleton,
        engine::skeleton_new(
            vec!["root".into()],
            vec![-1],
            vec![BoneTransform::IDENTITY],
            vec![glam::Mat4::IDENTITY]
        )
    ));
    let graph = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&graph);
    assert!(acacia_loader::engine::handle_set_loaded(
        &graph,
        engine::graph_new(
            skeleton.id(),
            vec![GraphNode::RestPose { out: 0 }, GraphNode::Output { input: 0 }],
            ParameterLayout::default(),
            vec![],
            1,
            0,
            vec![],
        )
    ));
    let entity = app.world.spawn();
    app.world.insert(entity, engine::animator_from_graph_handle(graph));
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: skeleton.clone(),
        },
    );
    app.world.insert(entity, PoseOutput::new(1));
    app.world.insert(entity, SkinningData { matrices: vec![] });
    (app, entity, skeleton)
}

fn request(world: &mut World, entity: Entity) -> u64 {
    let mut id = 0;
    let status = script(world, || {
        acacia_animator3d_capture_checkpoint(entity.into(), Out::from(&mut id))
    });
    assert_eq!(status, StatusCode::Ok);
    assert_ne!(id, 0);
    id
}

#[test]
fn capture_and_restore_run_at_update_boundaries_and_keep_primary_assets_pinned() {
    crate::register();
    let (mut app, entity, skeleton) = scene();
    app.add_exclusive_system_to_set(Phase::LateUpdate, "acacia::managed::late::finish", move |world| {
        world
            .get_component_mut::<Animator3D>(entity)
            .unwrap()
            .set_speed(2.0)
            .unwrap();
    });
    let restored = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let observe = restored.clone();
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, "script_active_transitions", move |world| {
        if observe.load(std::sync::atomic::Ordering::Relaxed) {
            assert_eq!(world.get_component::<Animator3D>(entity).unwrap().speed(), 2.0);
        }
    });
    acacia_scripting_core::script_commands::enter_deferred();
    let id = request(&mut app.world, entity);
    acacia_scripting_core::script_commands::exit_deferred();
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_status(id)),
        StatusCode::NotReady
    );
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_restore(id)),
        StatusCode::NotReady
    );
    app.schedule.run_frame(&mut app.world, FrameExecution::RenderOnly);
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_status(id)),
        StatusCode::NotReady
    );
    app.schedule.run_frame(&mut app.world, FrameExecution::UpdateOnly);
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_status(id)),
        StatusCode::Ok
    );
    assert_eq!(acacia_loader::engine::handle_ref_count(&skeleton), 3);
    let saved = AnimationSnapshot::capture(&app.world, entity)
        .unwrap()
        .to_bytes()
        .unwrap();
    app.world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .set_speed(9.0)
        .unwrap();
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_restore(id)),
        StatusCode::Ok
    );
    assert_eq!(app.world.get_component::<Animator3D>(entity).unwrap().speed(), 9.0);
    restored.store(true, std::sync::atomic::Ordering::Relaxed);
    app.schedule.run_frame(&mut app.world, FrameExecution::UpdateOnly);
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_status(id)),
        StatusCode::Ok
    );
    // A full update advances presentation history; compare exact state at restore,
    // before the next evaluation, and prove the owned checkpoint is reusable.
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_restore(id)),
        StatusCode::Ok
    );
    restore_pending(&mut app.world);
    assert_eq!(
        AnimationSnapshot::capture(&app.world, entity)
            .unwrap()
            .to_bytes()
            .unwrap(),
        saved
    );
    app.world.despawn(entity);
    assert_eq!(acacia_loader::engine::handle_ref_count(&skeleton), 2);
    assert_eq!(acacia_animation_checkpoint_release(id), StatusCode::Ok);
    assert_eq!(acacia_loader::engine::handle_ref_count(&skeleton), 1);
    assert_eq!(acacia_animation_checkpoint_release(id), StatusCode::Ok);
}

#[test]
fn checkpoint_rejects_changed_skeleton_and_dead_entity_without_partial_restore() {
    crate::register();
    let (mut app, entity, skeleton) = scene();
    let id = request(&mut app.world, entity);
    capture_pending(&mut app.world);
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_status(id)),
        StatusCode::Ok
    );
    let replacement = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&replacement);
    acacia_loader::engine::handle_set_loaded(&replacement, skeleton.get().unwrap().as_ref().clone());
    app.world.insert(entity, SkeletonRef { skeleton: replacement });
    app.world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .set_speed(7.0)
        .unwrap();
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_restore(id)),
        StatusCode::Ok
    );
    restore_pending(&mut app.world);
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_status(id)),
        StatusCode::InternalError
    );
    assert_eq!(app.world.get_component::<Animator3D>(entity).unwrap().speed(), 7.0);
    app.world.despawn(entity);
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_restore(id)),
        StatusCode::Ok
    );
    restore_pending(&mut app.world);
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_status(id)),
        StatusCode::InternalError
    );
    assert_eq!(acacia_animation_checkpoint_release(id), StatusCode::Ok);
}

#[test]
fn pending_disposal_failed_capture_and_engine_teardown_do_not_leak_tokens() {
    crate::register();
    let (mut app, entity, skeleton) = scene();
    let cancelled = request(&mut app.world, entity);
    acacia_animation_checkpoint_release(cancelled);
    capture_pending(&mut app.world);
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_status(cancelled)),
        StatusCode::InvalidArgument
    );
    assert_eq!(acacia_loader::engine::handle_ref_count(&skeleton), 2);
    let failed = request(&mut app.world, entity);
    app.world.remove::<PoseOutput>(entity);
    capture_pending(&mut app.world);
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_status(failed)),
        StatusCode::InternalError
    );
    assert_eq!(
        script(&mut app.world, || acacia_animation_checkpoint_restore(failed)),
        StatusCode::InvalidArgument
    );
    app.world.insert(entity, PoseOutput::new(1));
    let live = request(&mut app.world, entity);
    capture_pending(&mut app.world);
    assert_eq!(acacia_loader::engine::handle_ref_count(&skeleton), 3);
    drop(app);
    assert_eq!(acacia_loader::engine::handle_ref_count(&skeleton), 1);
    assert!(!is_live_handle(live));
    assert!(!is_live_handle(failed));
    acacia_animation_checkpoint_release(live);
}

#[test]
fn reused_checkpoint_slot_gets_new_generation_and_rejects_stale_handle() {
    crate::register();
    let (mut app, entity, _) = scene();
    let first = request(&mut app.world, entity);
    assert_eq!(acacia_animation_checkpoint_release(first), StatusCode::Ok);
    let second = request(&mut app.world, entity);
    assert_ne!(first, second);
    script(&mut app.world, || {
        assert_eq!(acacia_animation_checkpoint_status(first), StatusCode::InvalidArgument);
        assert_eq!(acacia_animation_checkpoint_restore(first), StatusCode::InvalidArgument);
        assert_eq!(acacia_animation_checkpoint_status(second), StatusCode::NotReady);
    });
    assert_eq!(acacia_animation_checkpoint_release(second), StatusCode::Ok);
}

#[test]
fn handles_cannot_cross_engine_instances_or_bypass_output_validation() {
    crate::register();
    let (mut first, entity, _) = scene();
    let id = request(&mut first.world, entity);
    let (mut second, second_entity, _) = scene();
    script(&mut second.world, || {
        assert_eq!(acacia_animation_checkpoint_status(id), StatusCode::InvalidArgument);
        assert_eq!(acacia_animation_checkpoint_restore(id), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_animator3d_capture_checkpoint(second_entity.into(), Out::null()),
            StatusCode::InvalidArgument
        );
    });
    let second_id = request(&mut second.world, second_entity);
    assert_ne!(id, second_id);
    assert_eq!(acacia_animation_checkpoint_status(id), StatusCode::NotReady);
    acacia_animation_checkpoint_release(id);
    acacia_animation_checkpoint_release(second_id);
}
