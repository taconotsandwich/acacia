use super::*;
use acacia_core::Entity;
use acacia_ecs::{Transform3D, World};
use acacia_navigation_ffi::status::{FFI_ERROR, FFI_FALSE, FFI_TRUE};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};
use glam::Vec3;

fn ffi_vec3(x: f32, y: f32, z: f32) -> FfiVec3 {
    FfiVec3 { x, y, z }
}

#[test]
fn destination_and_move_update_a_3d_agent() {
    let mut world = World::new();
    world.register_component::<acacia_navigation3d::NavMeshAgent3D>("NavMeshAgent3D");
    world.register_component::<Transform3D>("Transform3D");
    let entity = world.spawn();
    world.add_component(entity, acacia_navigation3d::NavMeshAgent3D::default());
    world.add_component(entity, Transform3D::default());
    let entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_nav_agent3d_set_destination(entity, FfiVec3 { x: 3.0, y: 0.0, z: 4.0 }),
            FFI_TRUE
        );
        assert_eq!(acacia_nav_agent3d_path_pending(entity), FFI_TRUE);
        let mut destination = FfiVec3 {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
        };
        assert_eq!(
            acacia_nav_agent3d_get_destination(entity, Out::from(&mut destination)),
            1
        );
        assert_eq!((destination.x, destination.y, destination.z), (3.0, 0.0, 4.0));
        assert_eq!(
            acacia_nav_agent3d_move_by(
                entity,
                FfiVec3 {
                    x: 1.0,
                    y: 0.0,
                    z: -2.0,
                }
            ),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            let entity = acacia_core::Entity::from(entity);
            assert_eq!(
                world.get_component::<Transform3D>(entity).unwrap().position,
                glam::Vec3::new(1.0, 0.0, -2.0)
            );
        });
        assert_eq!(acacia_nav_agent3d_reset_path(entity), StatusCode::Ok);
        assert_eq!(acacia_nav_agent3d_path_pending(entity), FFI_FALSE);
    })
    .expect("world pointer set");
}

#[test]
fn warp_clears_destination() {
    let mut world = World::new();
    world.register_component::<acacia_navigation3d::NavMeshAgent3D>("NavMeshAgent3D");
    let entity = world.spawn();
    world.add_component(entity, acacia_navigation3d::NavMeshAgent3D::default());
    let entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_nav_agent3d_set_destination(entity, FfiVec3 { x: 3.0, y: 0.0, z: 4.0 }),
            FFI_TRUE
        );
        assert_eq!(
            acacia_nav_agent3d_warp(
                entity,
                FfiVec3 {
                    x: 10.0,
                    y: 0.0,
                    z: 10.0,
                }
            ),
            StatusCode::Ok
        );
        let mut destination = ffi_vec3(0.0, 0.0, 0.0);
        assert_eq!(
            acacia_nav_agent3d_get_destination(entity, Out::from(&mut destination)),
            FFI_FALSE
        );
    })
    .expect("world pointer set");
}

#[test]
fn agent_without_component_reports_errors() {
    let mut world = World::new();
    world.register_component::<acacia_navigation3d::NavMeshAgent3D>("NavMeshAgent3D");
    let entity = world.spawn();
    let entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_nav_agent3d_set_destination(entity, ffi_vec3(0.0, 0.0, 0.0)),
            FFI_ERROR
        );
        assert_eq!(acacia_nav_agent3d_reset_path(entity), StatusCode::ComponentNotFound);
        assert_eq!(acacia_nav_agent3d_has_path(entity), FFI_ERROR);
        assert_eq!(acacia_nav_agent3d_has_reached(entity), FFI_ERROR);
        assert_eq!(acacia_nav_agent3d_is_on_off_mesh_link(entity), FFI_ERROR);
    })
    .expect("world pointer set");
}

#[test]
fn off_mesh_link_layout_matches_bindgen() {
    assert_eq!(std::mem::size_of::<FfiOffMeshLinkData>(), 36);
    assert_eq!(std::mem::align_of::<FfiOffMeshLinkData>(), 4);
}

fn world_with_agent_at(position: Vec3) -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<acacia_navigation3d::NavMeshAgent3D>("NavMeshAgent3D");
    world.register_component::<Transform3D>("Transform3D");
    let entity = world.spawn();
    world.add_component(entity, acacia_navigation3d::NavMeshAgent3D::default());
    world.add_component(
        entity,
        Transform3D {
            position,
            rotation: glam::Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    (world, entity)
}

#[test]
fn move_offsets_local_transform_without_clearing_destination() {
    let (mut world, entity) = world_with_agent_at(Vec3::new(5.0, 0.0, 7.0));
    world
        .get_component_mut::<acacia_navigation3d::NavMeshAgent3D>(entity)
        .unwrap()
        .set_destination(Vec3::new(10.0, 0.0, 10.0));
    let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_nav_agent3d_move_by(ffi_entity, FfiVec3 { x: 1.0, y: 0.0, z: 0.0 }),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<Transform3D>(entity).unwrap().position,
                Vec3::new(6.0, 0.0, 7.0)
            );
            assert_eq!(
                world
                    .get_component::<acacia_navigation3d::NavMeshAgent3D>(entity)
                    .unwrap()
                    .destination(),
                Some(Vec3::new(10.0, 0.0, 10.0))
            );
        });
    })
    .expect("world pointer set");
}

#[test]
fn desired_velocity_and_off_mesh_link_defaults_are_empty() {
    let (mut world, entity) = world_with_agent_at(Vec3::ZERO);
    let entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    enter_world(&mut world, |_| {
        let mut velocity = FfiVec3 {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
        };
        assert_eq!(
            acacia_nav_agent3d_get_desired_velocity(entity, Out::from(&mut velocity)),
            FFI_TRUE
        );
        assert_eq!((velocity.x, velocity.y, velocity.z), (0.0, 0.0, 0.0));

        let mut link = FfiOffMeshLinkData {
            start: ffi_vec3(0.0, 0.0, 0.0),
            end: ffi_vec3(0.0, 0.0, 0.0),
            bidirectional: 0,
            area: 0,
            _pad0: 0,
            _pad1: 0,
            width: 0.0,
            tag_len: 0,
        };
        assert_eq!(
            acacia_nav_agent3d_get_current_off_mesh_link(entity, Out::from(&mut link)),
            FFI_FALSE
        );
        assert_eq!(
            // SAFETY: a null buffer with capacity zero is an empty buffer.
            unsafe { acacia_nav_agent3d_get_current_off_mesh_link_tag(entity, std::ptr::null_mut(), 0) },
            0
        );
    })
    .expect("world pointer set");
}

#[test]
fn move_reports_dead_entities_and_missing_agents() {
    let mut world = World::new();
    world.register_component::<acacia_navigation3d::NavMeshAgent3D>("NavMeshAgent3D");
    world.register_component::<Transform3D>("Transform3D");
    let dead = world.spawn();
    world.despawn(dead);
    let live = world.spawn();
    let dead = FfiEntity((dead.generation() as u64) << 32 | dead.index() as u64);
    let live = FfiEntity((live.generation() as u64) << 32 | live.index() as u64);

    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_nav_agent3d_move_by(dead, ffi_vec3(0.0, 0.0, 0.0)),
            StatusCode::EntityDead
        );
        assert_eq!(
            acacia_nav_agent3d_move_by(live, ffi_vec3(0.0, 0.0, 0.0)),
            StatusCode::ComponentNotFound
        );
    })
    .expect("world pointer set");
}

#[test]
fn getters_with_null_out_report_the_argument() {
    let (mut world, entity) = world_with_agent_at(Vec3::ZERO);
    let entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    enter_world(&mut world, |_| {
        assert_eq!(acacia_nav_agent3d_get_velocity(entity, Out::null()), FFI_ERROR);
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(
            acacia_nav_agent3d_get_current_off_mesh_link(entity, Out::null()),
            FFI_ERROR
        );
        assert_eq!(peek_last_error(), "out_data: null pointer");
        assert_eq!(acacia_nav_agent3d_get_path_generation(entity, Out::null()), FFI_ERROR);
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(
            acacia_nav_agent3d_get_last_tiled_generation(entity, Out::null()),
            FFI_ERROR
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        let mut generation = u32::MAX;
        assert_eq!(
            acacia_nav_agent3d_get_path_generation(entity, Out::from(&mut generation)),
            FFI_TRUE
        );
        assert_eq!(generation, 0);
        let mut tiled_generation = u64::MAX;
        assert_eq!(
            acacia_nav_agent3d_get_last_tiled_generation(entity, Out::from(&mut tiled_generation)),
            FFI_TRUE
        );
        assert_eq!(tiled_generation, 0);
    })
    .expect("world pointer set");
}
