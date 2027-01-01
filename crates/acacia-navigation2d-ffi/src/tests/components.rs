use super::*;
use acacia_ecs::Component;
use acacia_navigation_ffi::component::{FfiNavMeshAgent, FfiNavMeshSurface};
use acacia_navigation2d::{NavMeshObstacle2D, NavMeshSurface2D};

fn world_with<C: Component>(component: C) -> (World, FfiEntity) {
    let mut world = World::new();
    world.register_component::<C>(std::any::type_name::<C>());
    let entity = world.spawn();
    world.add_component(entity, component);
    (world, FfiEntity::from(entity))
}

const SETTINGS: FfiNavMeshAgent = FfiNavMeshAgent {
    agent_type_id: 3,
    speed: 7.0,
    angular_speed: 1.0,
    acceleration: 2.0,
    stopping_distance: 0.25,
    radius: 0.75,
    avoidance_enabled: 0,
    avoidance_priority: 99,
    auto_braking: 0,
    _pad0: 0,
};

#[test]
fn agent_settings_are_read_back() {
    let (mut world, entity) = world_with(NavMeshAgent2D::default());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_nav_agent2d_set(entity, Some(&SETTINGS)), StatusCode::Ok);
        let mut read = FfiNavMeshAgent { speed: 0.0, ..SETTINGS };
        assert_eq!(acacia_nav_agent2d_get(entity, Out::from(&mut read)), StatusCode::Ok);
        assert_eq!(read, SETTINGS);
    })
    .expect("no world is bound");
}

#[test]
fn an_agent_refuses_each_setting_out_of_range_and_keeps_the_others() {
    let (mut world, entity) = world_with(NavMeshAgent2D::default());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_nav_agent2d_set(entity, Some(&SETTINGS)), StatusCode::Ok);
        let changed = FfiNavMeshAgent {
            agent_type_id: 8,
            ..SETTINGS
        };
        for refused in [
            FfiNavMeshAgent { speed: -1.0, ..changed },
            FfiNavMeshAgent {
                angular_speed: f32::NAN,
                ..changed
            },
            FfiNavMeshAgent {
                acceleration: f32::INFINITY,
                ..changed
            },
            FfiNavMeshAgent {
                stopping_distance: -0.5,
                ..changed
            },
            FfiNavMeshAgent {
                radius: -0.5,
                ..changed
            },
            FfiNavMeshAgent {
                avoidance_priority: 100,
                ..changed
            },
        ] {
            assert_eq!(
                acacia_nav_agent2d_set(entity, Some(&refused)),
                StatusCode::InvalidArgument
            );
        }
        let mut read = changed;
        assert_eq!(acacia_nav_agent2d_get(entity, Out::from(&mut read)), StatusCode::Ok);
        assert_eq!(read, SETTINGS, "a refused write changes nothing");
    })
    .expect("no world is bound");
}

#[test]
fn an_obstacle_takes_both_shapes_and_refuses_bad_ones() {
    let (mut world, entity) = world_with(NavMeshObstacle2D::default());
    let cuboid = FfiNavMeshObstacle2D {
        half_extents: ffi_vec2(1.0, 2.0),
        radius: 0.0,
        carve_move_threshold: 0.5,
        shape_kind: 0,
        carve: 0,
        _pad0: 0,
        _pad1: 0,
    };
    let round = FfiNavMeshObstacle2D {
        half_extents: ffi_vec2(0.0, 0.0),
        radius: 1.5,
        shape_kind: 1,
        carve: 1,
        ..cuboid
    };
    enter_world(&mut world, |_| {
        let read = || {
            let mut read = cuboid;
            assert_eq!(acacia_nav_obstacle2d_get(entity, Out::from(&mut read)), StatusCode::Ok);
            read
        };
        for good in [cuboid, round] {
            assert_eq!(acacia_nav_obstacle2d_set(entity, Some(&good)), StatusCode::Ok);
            assert_eq!(read(), good);
        }
        for refused in [
            FfiNavMeshObstacle2D { radius: 0.0, ..round },
            FfiNavMeshObstacle2D {
                half_extents: ffi_vec2(f32::NAN, 0.0),
                ..cuboid
            },
            FfiNavMeshObstacle2D {
                carve_move_threshold: -1.0,
                ..cuboid
            },
            FfiNavMeshObstacle2D {
                shape_kind: 2,
                ..cuboid
            },
        ] {
            assert_eq!(
                acacia_nav_obstacle2d_set(entity, Some(&refused)),
                StatusCode::InvalidArgument
            );
            assert_eq!(read(), round);
        }
    })
    .expect("no world is bound");
}

#[test]
fn surface_settings_and_agent_types_are_read_back() {
    let (mut world, entity) = world_with(NavMeshSurface2D::default());
    enter_world(&mut world, |_| {
        let settings = FfiNavMeshSurface {
            area_override: 4,
            has_area_override: 1,
            collect_children: 0,
            _pad0: 0,
        };
        assert_eq!(acacia_nav_surface2d_set(entity, Some(&settings)), StatusCode::Ok);
        let refused = FfiNavMeshSurface {
            area_override: 64,
            ..settings
        };
        assert_eq!(
            acacia_nav_surface2d_set(entity, Some(&refused)),
            StatusCode::InvalidArgument
        );
        let mut read = FfiNavMeshSurface {
            area_override: 0,
            has_area_override: 0,
            collect_children: 0,
            _pad0: 0,
        };
        assert_eq!(acacia_nav_surface2d_get(entity, Out::from(&mut read)), StatusCode::Ok);
        assert_eq!(read, settings);

        let ids = [5_u32, 2, 9];
        // SAFETY: `ids` is readable for its length.
        let wrote = unsafe { acacia_nav_surface2d_set_agent_types(entity, ids.as_ptr(), 3) };
        assert_eq!(wrote, StatusCode::Ok);
        let mut short = [0_u32; 2];
        // SAFETY: `short` is writable for its length.
        let (status, required) =
            out_value(|out| unsafe { acacia_nav_surface2d_get_agent_types(entity, short.as_mut_ptr(), 2, out) });
        assert_eq!((status, required, short), (StatusCode::Ok, 3, [5, 2]));
    })
    .expect("no world is bound");
}

#[test]
fn a_node_without_the_component_answers_that_it_is_missing() {
    let (mut world, _) = world_with(NavMeshAgent2D::default());
    let bare = FfiEntity::from(world.spawn());
    let dead = world.spawn();
    world.despawn(dead);
    enter_world(&mut world, |_| {
        let mut read = SETTINGS;
        assert_eq!(
            acacia_nav_agent2d_get(bare, Out::from(&mut read)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_nav_agent2d_set(FfiEntity::from(dead), Some(&SETTINGS)),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
}

#[test]
fn an_outline_is_read_back_and_refuses_points_that_are_not_finite() {
    let (mut world, entity) = world_with(NavMeshSurface2D::default());
    enter_world(&mut world, |_| {
        let points = [ffi_vec2(0.0, 0.0), ffi_vec2(4.0, 0.0), ffi_vec2(0.0, 4.0)];
        // SAFETY: `points` is readable for its length.
        let wrote = unsafe { acacia_nav_surface2d_set_outline(entity, points.as_ptr(), 3) };
        assert_eq!(wrote, StatusCode::Ok);
        let bad = [ffi_vec2(f32::NAN, 0.0)];
        // SAFETY: `bad` is readable for its length.
        let refused = unsafe { acacia_nav_surface2d_set_outline(entity, bad.as_ptr(), 1) };
        assert_eq!(refused, StatusCode::InvalidArgument);
        let mut read = [ffi_vec2(9.0, 9.0); 3];
        // SAFETY: `read` is writable for its length.
        let (status, required) =
            out_value(|out| unsafe { acacia_nav_surface2d_get_outline(entity, read.as_mut_ptr(), 3, out) });
        assert_eq!((status, required), (StatusCode::Ok, 3));
        assert_eq!(read, points);
    })
    .expect("no world is bound");
}

#[test]
fn a_warp_moves_the_node_onto_the_mesh_and_clears_the_destination() {
    let mut world = strip_world();
    world.register_component::<NavMeshAgent2D>("NavMeshAgent2D");
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<acacia_ecs::WorldTransform2D>("WorldTransform2D");
    let node = world.spawn();
    world.add_component(node, NavMeshAgent2D::default());
    world.add_component(node, Transform2D::default());
    let entity = FfiEntity::from(node);
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_nav_agent2d_set_destination(entity, ffi_vec2(9.0, 1.0)), FFI_TRUE);
        let far = out_value(|out| acacia_nav_agent2d_warp(entity, ffi_vec2(500.0, 1.0), out));
        assert_eq!(far, (StatusCode::Ok, FFI_FALSE), "nothing walkable is near");
        let mut destination = ORIGIN;
        assert_eq!(
            acacia_nav_agent2d_get_destination(entity, Out::from(&mut destination)),
            FFI_TRUE,
            "a warp that finds nothing changes nothing"
        );
        let near = out_value(|out| acacia_nav_agent2d_warp(entity, ffi_vec2(7.0, 2.25), out));
        assert_eq!(near, (StatusCode::Ok, FFI_TRUE));
        assert_eq!(
            acacia_nav_agent2d_get_destination(entity, Out::from(&mut destination)),
            FFI_FALSE
        );
        scope.with_mut(|world| {
            let position = world.get_component::<Transform2D>(node).unwrap().local_position();
            assert!((position - Vector2::new(7.0, 2.0)).length() < 1e-4, "got {position:?}");
        });
        let bad = out_value(|out| acacia_nav_agent2d_warp(entity, ffi_vec2(f32::NAN, 0.0), out));
        assert_eq!(bad.0, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}
