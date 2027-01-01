use super::*;
use acacia_ecs::Component;
use acacia_ffi_abi::out_value;
use acacia_navigation_ffi::component::{FfiNavMeshAgent, FfiNavMeshSurface};
use acacia_navigation3d::{NavMeshAgent3D, NavMeshObstacle3D, NavMeshSurface3D, OffMeshLink};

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
    let (mut world, entity) = world_with(NavMeshAgent3D::default());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_nav_agent3d_set(entity, Some(&SETTINGS)), StatusCode::Ok);
        let mut read = FfiNavMeshAgent { speed: 0.0, ..SETTINGS };
        assert_eq!(acacia_nav_agent3d_get(entity, Out::from(&mut read)), StatusCode::Ok);
        assert_eq!(read, SETTINGS);
    })
    .expect("no world is bound");
}

#[test]
fn an_agent_refuses_each_setting_out_of_range_and_keeps_the_others() {
    let (mut world, entity) = world_with(NavMeshAgent3D::default());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_nav_agent3d_set(entity, Some(&SETTINGS)), StatusCode::Ok);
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
                acacia_nav_agent3d_set(entity, Some(&refused)),
                StatusCode::InvalidArgument
            );
        }
        let mut read = changed;
        assert_eq!(acacia_nav_agent3d_get(entity, Out::from(&mut read)), StatusCode::Ok);
        assert_eq!(read, SETTINGS, "a refused write changes nothing");
    })
    .expect("no world is bound");
}

#[test]
fn an_obstacle_takes_both_shapes_and_refuses_bad_ones() {
    let (mut world, entity) = world_with(NavMeshObstacle3D::default());
    let cuboid = FfiNavMeshObstacle3D {
        half_extents: ffi_vec3(1.0, 2.0, 3.0),
        radius: 0.0,
        height: 0.0,
        carve_move_threshold: 0.5,
        shape_kind: 0,
        carve: 0,
        _pad0: 0,
        _pad1: 0,
    };
    let round = FfiNavMeshObstacle3D {
        half_extents: ffi_vec3(0.0, 0.0, 0.0),
        radius: 1.5,
        height: 2.0,
        shape_kind: 1,
        carve: 1,
        ..cuboid
    };
    enter_world(&mut world, |_| {
        let read = || {
            let mut read = cuboid;
            assert_eq!(acacia_nav_obstacle3d_get(entity, Out::from(&mut read)), StatusCode::Ok);
            read
        };
        for good in [cuboid, round] {
            assert_eq!(acacia_nav_obstacle3d_set(entity, Some(&good)), StatusCode::Ok);
            assert_eq!(read(), good);
        }
        for refused in [
            FfiNavMeshObstacle3D { radius: 0.0, ..round },
            FfiNavMeshObstacle3D {
                half_extents: ffi_vec3(f32::NAN, 0.0, 0.0),
                ..cuboid
            },
            FfiNavMeshObstacle3D {
                carve_move_threshold: -1.0,
                ..cuboid
            },
            FfiNavMeshObstacle3D {
                shape_kind: 2,
                ..cuboid
            },
        ] {
            assert_eq!(
                acacia_nav_obstacle3d_set(entity, Some(&refused)),
                StatusCode::InvalidArgument
            );
            assert_eq!(read(), round);
        }
    })
    .expect("no world is bound");
}

#[test]
fn surface_settings_and_agent_types_are_read_back() {
    let (mut world, entity) = world_with(NavMeshSurface3D::default());
    enter_world(&mut world, |_| {
        let settings = FfiNavMeshSurface {
            area_override: 4,
            has_area_override: 1,
            collect_children: 0,
            _pad0: 0,
        };
        assert_eq!(acacia_nav_surface3d_set(entity, Some(&settings)), StatusCode::Ok);
        let refused = FfiNavMeshSurface {
            area_override: 64,
            ..settings
        };
        assert_eq!(
            acacia_nav_surface3d_set(entity, Some(&refused)),
            StatusCode::InvalidArgument
        );
        let mut read = FfiNavMeshSurface {
            area_override: 0,
            has_area_override: 0,
            collect_children: 0,
            _pad0: 0,
        };
        assert_eq!(acacia_nav_surface3d_get(entity, Out::from(&mut read)), StatusCode::Ok);
        assert_eq!(read, settings);

        let ids = [5_u32, 2, 9];
        // SAFETY: `ids` is readable for its length.
        let wrote = unsafe { acacia_nav_surface3d_set_agent_types(entity, ids.as_ptr(), 3) };
        assert_eq!(wrote, StatusCode::Ok);
        let mut short = [0_u32; 2];
        // SAFETY: `short` is writable for its length.
        let (status, required) =
            out_value(|out| unsafe { acacia_nav_surface3d_get_agent_types(entity, short.as_mut_ptr(), 2, out) });
        assert_eq!((status, required, short), (StatusCode::Ok, 3, [5, 2]));
    })
    .expect("no world is bound");
}

#[test]
fn a_node_without_the_component_answers_that_it_is_missing() {
    let (mut world, _) = world_with(NavMeshAgent3D::default());
    let bare = FfiEntity::from(world.spawn());
    let dead = world.spawn();
    world.despawn(dead);
    enter_world(&mut world, |_| {
        let mut read = SETTINGS;
        assert_eq!(
            acacia_nav_agent3d_get(bare, Out::from(&mut read)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_nav_agent3d_set(FfiEntity::from(dead), Some(&SETTINGS)),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
}

#[test]
fn an_off_mesh_link_is_read_back_and_refuses_a_bad_width() {
    let (mut world, entity) = world_with(OffMeshLink::default());
    enter_world(&mut world, |_| {
        let mut link = FfiOffMeshLinkData {
            start: ffi_vec3(1.0, 0.0, 0.0),
            end: ffi_vec3(4.0, 0.0, 0.0),
            bidirectional: 0,
            area: 5,
            _pad0: 0,
            _pad1: 0,
            width: 1.25,
            tag_len: 6,
        };
        // SAFETY: the tag is `tag_len` readable UTF-8 bytes.
        let set =
            |link: &FfiOffMeshLinkData| unsafe { acacia_nav_off_mesh_link_set(entity, Some(link), b"ladder".as_ptr()) };
        assert_eq!(set(&link), StatusCode::Ok);
        let written = link;
        link.width = 0.0;
        assert_eq!(set(&link), StatusCode::InvalidArgument);
        link.width = 1.25;
        link.area = 64;
        assert_eq!(set(&link), StatusCode::InvalidArgument);

        let mut read = link;
        assert_eq!(
            acacia_nav_off_mesh_link_get(entity, Out::from(&mut read)),
            StatusCode::Ok
        );
        assert_eq!((read.start, read.end), (written.start, written.end));
        assert_eq!(
            (read.bidirectional, read.area, read.width, read.tag_len),
            (0, 5, 1.25, 6)
        );
        let mut tag = [0_u8; 6];
        // SAFETY: `tag` is writable for its length.
        let (status, required) =
            out_value(|out| unsafe { acacia_nav_off_mesh_link_get_tag(entity, tag.as_mut_ptr(), 6, out) });
        assert_eq!((status, required, &tag), (StatusCode::Ok, 6, b"ladder"));
    })
    .expect("no world is bound");
}
