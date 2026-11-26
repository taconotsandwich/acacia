use super::*;
use acacia_ecs::{LocalTransform2D, World};
use acacia_navigation_core::ffi::{FFI_ERROR, FFI_FALSE, FFI_TRUE};
use acacia_navigation2d::NavMeshAgent2D;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::{read_component, write_component_or_report};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};
use glam::Vec2;

#[test]
fn destination_and_move_update_a_2d_agent() {
    let mut world = World::new();
    world.register_component::<acacia_navigation2d::NavMeshAgent2D>("NavMeshAgent2D");
    world.register_component::<LocalTransform2D>("LocalTransform2D");
    let entity = world.spawn();
    world.add_component(entity, acacia_navigation2d::NavMeshAgent2D::default());
    world.add_component(entity, LocalTransform2D::default());
    let entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_nav_agent2d_set_destination(entity, FfiVec2 { x: 3.0, y: 4.0 }),
            FFI_TRUE
        );
        let mut destination = FfiVec2 {
            x: f32::NAN,
            y: f32::NAN,
        };
        assert_eq!(
            acacia_nav_agent2d_get_destination(entity, Out::from(&mut destination)),
            FFI_TRUE
        );
        assert_eq!((destination.x, destination.y), (3.0, 4.0));
        assert_eq!(
            acacia_nav_agent2d_move(entity, FfiVec2 { x: 1.0, y: -2.0 }),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            let entity = acacia_core::Entity::from(entity);
            assert_eq!(
                world
                    .get_component::<LocalTransform2D>(entity)
                    .unwrap()
                    .position,
                glam::Vec2::new(1.0, -2.0)
            );
        });
        assert_eq!(acacia_nav_agent2d_reset_path(entity), StatusCode::Ok);
        assert_eq!(acacia_nav_agent2d_path_pending(entity), FFI_FALSE);
    })
    .expect("world pointer set");
}

#[test]
fn getter_with_null_out_reports_the_argument() {
    let mut world = World::new();
    world.register_component::<acacia_navigation2d::NavMeshAgent2D>("NavMeshAgent2D");
    let entity = world.spawn();
    world.add_component(entity, acacia_navigation2d::NavMeshAgent2D::default());
    let entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_nav_agent2d_get_velocity(entity, Out::null()),
            FFI_ERROR
        );
        assert_eq!(peek_last_error(), "out: null pointer");
    })
    .expect("world pointer set");
}

#[test]
fn scripting_access_mutates_navigation_agent_2d() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent2D>("NavMeshAgent2D");
    let entity = world.spawn();
    world.add_component(entity, NavMeshAgent2D::default());
    enter_world(&mut world, |_| {
        let target = Vec2::new(3.0, 4.0);
        write_component_or_report::<NavMeshAgent2D, _>(
            entity,
            "entity has no NavMeshAgent2D",
            |agent| agent.set_destination(target),
        )
        .expect("the scripting bridge can mutate the moved component");

        assert_eq!(
            read_component::<NavMeshAgent2D, _>(entity, NavMeshAgent2D::destination).unwrap(),
            Some(target)
        );
    })
    .expect("no world is bound");
}
