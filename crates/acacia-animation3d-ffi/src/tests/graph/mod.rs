use std::sync::Arc;

use acacia_animation3d::graph::parameter::ParameterLayout;
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred};

use super::*;
use acacia_ffi_abi::Out;

struct DispatchStateGuard;

impl Drop for DispatchStateGuard {
    fn drop(&mut self) {
        exit_deferred();
        acacia_scripting_ffi::domain_commands::clear_domain_commands();
    }
}

fn reset_dispatch_state() {
    crate::register();
    exit_deferred();
    acacia_scripting_ffi::domain_commands::clear_domain_commands();
}

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Animator3D>("Animator3D");
    world
}

fn test_graph(state_size: u32) -> Arc<AnimationGraph3D> {
    Arc::new(engine::graph_new(
        AssetId::NIL,
        Vec::new(),
        ParameterLayout::default(),
        Vec::new(),
        1,
        state_size,
        Vec::new(),
    ))
}

#[test]
fn set_graph_rebinds_and_clears_previous_runtime_state() {
    crate::register();
    reset_dispatch_state();
    let mut world = setup_world();
    let _guard = DispatchStateGuard;
    let entity = world.spawn();
    let old_id = AssetId::new();
    let new_id = AssetId::new();
    let old_graph = test_graph(4);
    let mut animator = engine::animator_new(old_id, 4, &ParameterLayout::default());
    engine::animator_sync_to_graph(&mut animator, &old_graph);
    engine::animator_graph_instance_mut(&mut animator)
        .state
        .copy_from_slice(&[1, 2, 3, 4]);
    engine::animator_graph_instance_mut(&mut animator)
        .runtime
        .previous_entity_global = Some(glam::Mat4::IDENTITY);
    assert_eq!(Arc::strong_count(&old_graph), 2);
    world.add_component(entity, animator);

    let status = enter_world(&mut world, |_| {
        acacia_animator3d_set_graph(FfiEntity::from(entity), Some(new_id.value().as_bytes()))
    })
    .expect("no world is bound");

    assert_eq!(status, StatusCode::Ok);
    let animator = world.get_component::<Animator3D>(entity).unwrap();
    assert_eq!(engine::animator_graph_instance(&animator).graph_id(), new_id);
    assert!(engine::animator_graph_instance(&animator).state.is_empty());
    assert!(
        engine::animator_graph_instance(&animator)
            .runtime
            .previous_entity_global
            .is_none()
    );
    assert_eq!(Arc::strong_count(&old_graph), 1);
    drop(animator);

    let mut out = [0_u8; 16];
    assert_eq!(
        enter_world(&mut world, |_| {
            acacia_animator3d_graph(FfiEntity::from(entity), Out::from(&mut out))
        })
        .expect("no world is bound"),
        StatusCode::Ok
    );
    assert_eq!(out, *new_id.value().as_bytes());
}

#[test]
fn set_graph_resets_state_when_rebinding_the_same_asset_id() {
    crate::register();
    reset_dispatch_state();
    let mut world = setup_world();
    let _guard = DispatchStateGuard;
    let entity = world.spawn();
    let graph_id = AssetId::new();
    let graph = test_graph(4);
    let mut animator = engine::animator_new(graph_id, 4, &ParameterLayout::default());
    engine::animator_sync_to_graph(&mut animator, &graph);
    engine::animator_graph_instance_mut(&mut animator)
        .state
        .copy_from_slice(&[9, 8, 7, 6]);
    engine::animator_graph_instance_mut(&mut animator)
        .runtime
        .previous_entity_global = Some(glam::Mat4::IDENTITY);
    assert_eq!(Arc::strong_count(&graph), 2);
    world.add_component(entity, animator);

    assert_eq!(
        enter_world(&mut world, |_| {
            acacia_animator3d_set_graph(FfiEntity::from(entity), Some(graph_id.value().as_bytes()))
        })
        .expect("no world is bound"),
        StatusCode::Ok
    );

    let animator = world.get_component::<Animator3D>(entity).unwrap();
    assert_eq!(engine::animator_graph_instance(&animator).graph_id(), graph_id);
    assert!(engine::animator_graph_instance(&animator).state.is_empty());
    assert!(
        engine::animator_graph_instance(&animator)
            .runtime
            .previous_entity_global
            .is_none()
    );
    assert_eq!(Arc::strong_count(&graph), 1);
}

#[test]
fn graph_writes_nil_for_an_unbound_animator() {
    crate::register();
    reset_dispatch_state();
    let mut world = setup_world();
    let _guard = DispatchStateGuard;
    let entity = world.spawn();
    world.add_component(
        entity,
        engine::animator_new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    let mut out = [0xff; 16];

    assert_eq!(
        enter_world(&mut world, |_| {
            acacia_animator3d_graph(FfiEntity::from(entity), Out::from(&mut out))
        })
        .expect("no world is bound"),
        StatusCode::Ok
    );
    assert_eq!(out, [0; 16]);
}

#[test]
fn graph_ids_must_not_be_null() {
    crate::register();
    reset_dispatch_state();
    let _guard = DispatchStateGuard;

    assert_eq!(
        acacia_animator3d_set_graph(FfiEntity(1), None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "asset_id_ptr: null pointer");
    assert_eq!(
        acacia_animator3d_graph(FfiEntity(1), Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_asset_id_ptr: null pointer");
}

#[test]
fn graph_calls_reject_dead_entities() {
    crate::register();
    reset_dispatch_state();
    let mut world = setup_world();
    let _guard = DispatchStateGuard;
    let entity = world.spawn();
    assert!(world.despawn(entity));
    let id = AssetId::new();
    let mut out = [0_u8; 16];

    assert_eq!(
        enter_world(&mut world, |_| {
            acacia_animator3d_set_graph(FfiEntity::from(entity), Some(id.value().as_bytes()))
        })
        .expect("no world is bound"),
        StatusCode::EntityDead
    );
    assert_eq!(
        enter_world(&mut world, |_| {
            acacia_animator3d_graph(FfiEntity::from(entity), Out::from(&mut out))
        })
        .expect("no world is bound"),
        StatusCode::EntityDead
    );

    enter_deferred();
    assert_eq!(
        enter_world(&mut world, |_| {
            acacia_animator3d_set_graph(FfiEntity::from(entity), Some(id.value().as_bytes()))
        })
        .expect("no world is bound"),
        StatusCode::EntityDead
    );
    assert!(acacia_scripting_ffi::domain_commands::take_domain_commands().is_empty());
    exit_deferred();
}

#[test]
fn graph_calls_report_a_missing_animator() {
    crate::register();
    reset_dispatch_state();
    let mut world = setup_world();
    let _guard = DispatchStateGuard;
    let entity = world.spawn();
    let id = AssetId::new();
    let mut out = [0_u8; 16];

    assert_eq!(
        enter_world(&mut world, |_| {
            acacia_animator3d_set_graph(FfiEntity::from(entity), Some(id.value().as_bytes()))
        })
        .expect("no world is bound"),
        StatusCode::ComponentNotFound
    );
    assert_eq!(
        enter_world(&mut world, |_| {
            acacia_animator3d_graph(FfiEntity::from(entity), Out::from(&mut out))
        })
        .expect("no world is bound"),
        StatusCode::ComponentNotFound
    );

    enter_deferred();
    assert_eq!(
        enter_world(&mut world, |_| {
            acacia_animator3d_set_graph(FfiEntity::from(entity), Some(id.value().as_bytes()))
        })
        .expect("no world is bound"),
        StatusCode::ComponentNotFound
    );
    assert!(acacia_scripting_ffi::domain_commands::take_domain_commands().is_empty());
    exit_deferred();
}

#[test]
fn graph_calls_report_a_missing_world() {
    crate::register();
    reset_dispatch_state();
    let _guard = DispatchStateGuard;
    let id = AssetId::new();
    let mut out = [0_u8; 16];

    assert_eq!(
        acacia_animator3d_set_graph(FfiEntity(1), Some(id.value().as_bytes())),
        StatusCode::InternalError
    );
    assert_eq!(
        acacia_animator3d_graph(FfiEntity(1), Out::from(&mut out)),
        StatusCode::InternalError
    );

    enter_deferred();
    assert_eq!(
        acacia_animator3d_set_graph(FfiEntity(1), Some(id.value().as_bytes())),
        StatusCode::InternalError
    );
    assert!(acacia_scripting_ffi::domain_commands::take_domain_commands().is_empty());
    exit_deferred();
}

#[test]
fn deferred_set_graph_queues_without_mutating_until_applied() {
    crate::register();
    reset_dispatch_state();
    let mut world = setup_world();
    let _guard = DispatchStateGuard;
    let entity = world.spawn();
    let old_id = AssetId::new();
    let new_id = AssetId::new();
    let mut animator = engine::animator_new(old_id, 4, &ParameterLayout::default());
    engine::animator_graph_instance_mut(&mut animator)
        .state
        .copy_from_slice(&[5, 6, 7, 8]);
    world.add_component(entity, animator);
    enter_deferred();

    assert_eq!(
        enter_world(&mut world, |_| {
            acacia_animator3d_set_graph(FfiEntity::from(entity), Some(new_id.value().as_bytes()))
        })
        .expect("no world is bound"),
        StatusCode::Ok
    );
    {
        let animator = world.get_component::<Animator3D>(entity).unwrap();
        assert_eq!(engine::animator_graph_instance(&animator).graph_id(), old_id);
        assert_eq!(engine::animator_graph_instance(&animator).state, [5, 6, 7, 8]);
    }

    let commands = acacia_scripting_ffi::domain_commands::take_domain_commands();
    assert_eq!(commands.len(), 1);
    exit_deferred();
    acacia_scripting_ffi::domain_commands::apply_domain_commands(&mut world, commands);

    let animator = world.get_component::<Animator3D>(entity).unwrap();
    assert_eq!(engine::animator_graph_instance(&animator).graph_id(), new_id);
    assert!(engine::animator_graph_instance(&animator).state.is_empty());
}
