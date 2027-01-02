use super::*;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation2d::{NavMeshSurface2D, NavigationSettings2D};

const SETTINGS: FfiNavMeshBakeSettings2D = FfiNavMeshBakeSettings2D {
    max_verts_per_poly: 3,
    pad: [0; 3],
};

fn square(min: f32, max: f32) -> [FfiVec2; 4] {
    [
        ffi_vec2(min, min),
        ffi_vec2(max, min),
        ffi_vec2(max, max),
        ffi_vec2(min, max),
    ]
}

fn outline(handle: u64, area: u8) {
    let points = square(0.0, 12.0);
    // SAFETY: points holds four readable values for this call.
    assert!(unsafe { acacia_nav2d_builder_add_outline(handle, points.as_ptr(), 4, area) });
}

#[test]
fn bake_settings_layout_and_builder_lifetime() {
    assert_eq!(size_of::<FfiNavMeshBakeSettings2D>(), 4);
    assert_eq!(align_of::<FfiNavMeshBakeSettings2D>(), 1);
    assert_eq!(offset_of!(FfiNavMeshBakeSettings2D, pad), 1);
    let handle = acacia_nav2d_builder_create();
    assert_ne!(handle, 0);
    outline(handle, 255);
    assert!(acacia_nav2d_builder_clear(handle));
    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_nav2d_builder_bake(handle, SETTINGS, 0),
            StatusCode::InvalidArgument
        );
    })
    .unwrap();
    assert!(acacia_nav2d_builder_destroy(handle));
    assert!(!acacia_nav2d_builder_destroy(handle));
    assert!(!acacia_nav2d_builder_clear(handle));
    assert_eq!(
        acacia_nav2d_builder_bake(handle, SETTINGS, 0),
        StatusCode::InvalidHandle
    );
    let next = acacia_nav2d_builder_create();
    assert_ne!(next, handle);
    assert!(!acacia_nav2d_builder_destroy(handle));
    assert!(acacia_nav2d_builder_clear(next));
    assert!(acacia_nav2d_builder_destroy(next));
}

#[test]
fn builder_rejects_bad_inputs_and_reports_missing_world() {
    let handle = acacia_nav2d_builder_create();
    // SAFETY: null with zero count has no readable memory requirement.
    assert!(!unsafe { acacia_nav2d_builder_add_outline(handle, std::ptr::null(), 0, 0) });
    let points = square(0.0, 12.0);
    // SAFETY: every call reads within the four-element array.
    unsafe {
        assert!(!acacia_nav2d_builder_add_outline(handle, points.as_ptr(), 4, 64));
        assert!(!acacia_nav2d_builder_add_obstacle_polygon(handle, points.as_ptr(), 2));
        assert!(!acacia_nav2d_builder_add_obstacle_polyline(handle, points.as_ptr(), 1));
    }
    assert!(!acacia_nav2d_builder_add_obstacle_circle(handle, ORIGIN, f32::NAN));
    assert!(!acacia_nav2d_builder_add_obstacle_box(handle, ORIGIN, ORIGIN, 0.0));
    outline(handle, 0);
    assert_eq!(
        acacia_nav2d_builder_bake(handle, SETTINGS, 0),
        StatusCode::InternalError
    );
    assert_eq!(
        acacia_nav2d_builder_add_sources(handle, FfiEntity(0)),
        StatusCode::InternalError
    );
    assert_eq!(acacia_nav2d_bake_scene(0), StatusCode::InternalError);
    assert!(acacia_nav2d_builder_destroy(handle));
}

#[test]
fn builder_bakes_each_obstacle_input_using_configured_agent_radius_and_area_costs() {
    let mut world = World::new();
    world.insert_resource(NavigationSettings {
        agent_types: vec![AgentType {
            id: NavAgentTypeId::new(7),
            radius: 0.5,
            ..Default::default()
        }],
        ..Default::default()
    });
    let mut costs = NavAreaCosts::default();
    costs
        .set(NavAgentTypeId::new(7), NavAreaId::new(3).unwrap(), 9.0)
        .unwrap();
    world.insert_resource(costs);
    let handle = acacia_nav2d_builder_create();
    outline(handle, 3);
    assert!(acacia_nav2d_builder_add_obstacle_circle(
        handle,
        ffi_vec2(3.0, 3.0),
        1.0
    ));
    assert!(acacia_nav2d_builder_add_obstacle_box(
        handle,
        ffi_vec2(8.0, 3.0),
        ffi_vec2(1.0, 1.0),
        0.0
    ));
    let polygon = square(7.0, 9.0);
    let edge = [ffi_vec2(5.0, 0.0), ffi_vec2(5.0, 12.0)];
    // SAFETY: both arrays have their declared readable lengths.
    unsafe {
        assert!(acacia_nav2d_builder_add_obstacle_polygon(handle, polygon.as_ptr(), 4));
        assert!(acacia_nav2d_builder_add_obstacle_polyline(handle, edge.as_ptr(), 2));
    }
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_nav2d_builder_bake(handle, SETTINGS, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_nav2d_builder_bake(handle, SETTINGS, 7), StatusCode::Ok);
        scope.with_mut(|world| {
            let nav = world.resource::<NavigationWorld2D>();
            let query = acacia_navigation2d::engine::query(&nav, NavAgentTypeId::new(7)).unwrap();
            assert_eq!(query.area_cost(3), 9.0);
            assert!(
                query
                    .nav_mesh()
                    .polygons()
                    .iter()
                    .all(|polygon| polygon.area == 3 && polygon.vertex_indices.len() <= 3)
            );
            for point in [
                Vector2::new(3.0, 3.0),
                Vector2::new(4.25, 3.0),
                Vector2::new(8.0, 3.0),
                Vector2::splat(8.0),
            ] {
                assert!(query.nav_mesh().locate(point.to_glam()).is_none(), "{point:?}");
            }
            assert!(!query.is_reachable(Vector2::new(1.0, 6.0).to_glam(), Vector2::new(11.0, 6.0).to_glam()));
        });
        assert_eq!(
            acacia_nav2d_builder_bake(
                handle,
                FfiNavMeshBakeSettings2D {
                    max_verts_per_poly: 2,
                    ..SETTINGS
                },
                7
            ),
            StatusCode::InvalidArgument
        );
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<NavigationWorld2D>()
                    .nav_mesh_generation(NavAgentTypeId::new(7)),
                1
            )
        });
    })
    .unwrap();
    assert!(acacia_nav2d_builder_destroy(handle));
}

#[test]
fn rooted_sources_and_scene_bake_load_the_world_and_reject_dead_roots() {
    let mut world = World::new();
    world.register_component::<NavMeshSurface2D>("NavMeshSurface2D");
    let root = world.spawn();
    world.add_component(
        root,
        NavMeshSurface2D::default().with_outline(
            square(0.0, 12.0)
                .into_iter()
                .map(|point| Vector2::new(point.x, point.y))
                .collect(),
        ),
    );
    let mut config = NavigationSettings2D::default();
    config.bake = config.bake.with_max_verts_per_poly(3).unwrap();
    world.insert_resource(config);
    let handle = acacia_nav2d_builder_create();
    enter_world(&mut world, |scope| {
        let root = acacia_scripting_core::ffi::access::ffi_entity(root);
        assert_eq!(acacia_nav2d_builder_add_sources(handle, root), StatusCode::Ok);
        assert_eq!(acacia_nav2d_builder_bake(handle, SETTINGS, 0), StatusCode::Ok);
        assert_eq!(acacia_nav2d_bake_scene(0), StatusCode::Ok);
        scope.with_mut(|world| {
            let nav = world.resource::<NavigationWorld2D>();
            assert_eq!(nav.nav_mesh_generation(NavAgentTypeId::new(0)), 2);
            let mesh = acacia_navigation2d::engine::query(&nav, NavAgentTypeId::new(0))
                .unwrap()
                .nav_mesh();
            assert_eq!(mesh.bounds().to_script(), (Vector2::splat(0.5), Vector2::splat(11.5)));
            assert!(mesh.polygons().iter().all(|polygon| polygon.vertex_indices.len() <= 3));
        });
        scope.with_mut(|world| {
            world.despawn(acacia_core::Entity::from(root));
        });
        assert_eq!(acacia_nav2d_builder_add_sources(handle, root), StatusCode::EntityDead);
        assert_eq!(acacia_nav2d_bake_scene(0), StatusCode::InvalidArgument);
        assert_eq!(crate::acacia_nav2d_bake_last_error(), 0, "no walkable area");
        assert_eq!(acacia_nav2d_bake_scene(77), StatusCode::InvalidArgument);
        assert_eq!(crate::acacia_nav2d_bake_last_error(), 3, "unknown agent type");
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<NavigationWorld2D>()
                    .nav_mesh_generation(NavAgentTypeId::new(0)),
                2
            )
        });
    })
    .unwrap();
    assert!(acacia_nav2d_builder_destroy(handle));
}
