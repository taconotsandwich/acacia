use super::*;
use acacia_ecs::World;
use acacia_ffi_abi::{Out, out_value};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation::debug::{NavDebugConfig, NavDebugDrawBuffer, NavDebugFlags};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

#[test]
fn every_navigation_export_is_registered() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let missing =
        acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports(&source, &DOMAIN_FFI_EXPORTS).unwrap();
    assert!(missing.is_empty(), "unregistered navigation exports: {missing:?}");
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "acacia-navigation-ffi");
}

fn world_with_debug() -> World {
    let mut world = World::new();
    world.insert_resource(NavDebugConfig::default());
    world.insert_resource(NavDebugDrawBuffer::new());
    world
}

fn world_with_area_costs() -> World {
    let mut world = World::new();
    world.insert_resource(NavAreaCosts::default());
    world
}

#[test]
fn a_removed_path_handle_never_names_a_later_path() {
    let paths = query::AsyncPathTable::<(), &str>::new();
    let first = paths.insert("first");
    paths.remove(first);
    paths.remove(first);
    let second = paths.insert("second");
    assert!(first != 0 && second != 0 && first != second);
    assert!(!paths.is_complete(first, |_| panic!("polled a removed path")));
    assert!(paths.is_complete(second, |&path| path == "second"));
    assert!(!paths.is_complete(0, |_| panic!("polled a null handle")));
}

#[test]
fn set_enabled_no_world_returns_error() {
    let status = acacia_nav_debug_set_enabled(1);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn set_enabled_round_trips() {
    let mut world = world_with_debug();
    enter_world(&mut world, |scope| {
        scope.with_mut(|world| assert!(!world.resource::<NavDebugConfig>().enabled));

        let status = acacia_nav_debug_set_enabled(1);
        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(|world| assert!(world.resource::<NavDebugConfig>().enabled));

        let status = acacia_nav_debug_set_enabled(0);
        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(|world| assert!(!world.resource::<NavDebugConfig>().enabled));
    })
    .expect("no world is bound");
}

#[test]
fn set_get_flags_round_trips() {
    let mut world = world_with_debug();
    enter_world(&mut world, |_| {
        let bits = (NavDebugFlags::WALKABLE_POLYGONS | NavDebugFlags::AGENT_PATHS).bits();
        let status = acacia_nav_debug_set_flags(bits);
        assert_eq!(status, StatusCode::Ok);
        let (status, out) =
            out_value((|out| acacia_nav_debug_get_flags(out)) as for<'out> fn(Out<'out, u32>) -> StatusCode);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, bits);
    })
    .expect("no world is bound");
}

#[test]
fn set_get_overlay_alpha_clamps_to_unit_range() {
    let mut world = world_with_debug();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_nav_debug_set_overlay_alpha(2.0), StatusCode::Ok);
        let (status, alpha) =
            out_value((|out| acacia_nav_debug_get_overlay_alpha(out)) as for<'out> fn(Out<'out, f32>) -> StatusCode);
        assert_eq!(status, StatusCode::Ok);
        assert!((alpha - 1.0).abs() < 1e-5);

        assert_eq!(acacia_nav_debug_set_overlay_alpha(-1.0), StatusCode::Ok);
        let (status, alpha) =
            out_value((|out| acacia_nav_debug_get_overlay_alpha(out)) as for<'out> fn(Out<'out, f32>) -> StatusCode);
        assert_eq!(status, StatusCode::Ok);
        assert!((alpha - 0.0).abs() < 1e-5);
    })
    .expect("no world is bound");
}

#[test]
fn get_flags_null_out_reports_the_argument() {
    let mut world = world_with_debug();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_nav_debug_get_flags(Out::null()), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_flags: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn ffi_set_get_area_cost_roundtrips() {
    let mut world = world_with_area_costs();
    enter_world(&mut world, |_| {
        let status = acacia_nav_set_area_cost(0, 3, 0.5);
        assert_eq!(status, StatusCode::Ok);
        let cost = acacia_nav_get_area_cost(0, 3);
        assert!((cost - 0.5).abs() < 1e-5, "got cost {cost}");
    })
    .expect("no world is bound");
}

#[test]
fn area_cost_set_before_any_nav_mesh_is_kept_for_that_agent_type() {
    let mut world = world_with_area_costs();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_nav_set_area_cost(4, 7, 3.0), StatusCode::Ok);
        assert_eq!(acacia_nav_get_area_cost(4, 7), 3.0);
        assert_eq!(acacia_nav_get_area_cost(0, 7), 1.0);
        scope.with_mut(|world| {
            let costs = world.resource::<NavAreaCosts>();
            assert_eq!(costs.get(NavAgentTypeId::new(4), NavAreaId::new(7).unwrap()), 3.0);
            assert_eq!(acacia_navigation::engine::area_costs_generation(&costs), 1);
        });
    })
    .expect("no world is bound");
}

#[test]
fn area_cost_rejects_areas_from_64_up() {
    let mut world = world_with_area_costs();
    enter_world(&mut world, |scope| {
        for area in [64, 255, 256, u32::MAX] {
            assert_eq!(acacia_nav_set_area_cost(0, area, 1.0), StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), "area index must be below 64");
            assert!(acacia_nav_get_area_cost(0, area).is_nan());
            assert_eq!(peek_last_error(), "area index must be below 64");
        }
        scope.with_mut(|world| {
            assert_eq!(
                acacia_navigation::engine::area_costs_generation(&world.resource::<NavAreaCosts>()),
                0
            )
        });
    })
    .expect("no world is bound");
}

#[test]
fn area_cost_rejects_negative_and_non_finite_costs() {
    let mut world = world_with_area_costs();
    enter_world(&mut world, |_| {
        for cost in [-1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(acacia_nav_set_area_cost(0, 3, cost), StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), "area cost must be finite and non-negative");
        }
        assert_eq!(acacia_nav_get_area_cost(0, 3), 1.0);
    })
    .expect("no world is bound");
}

#[test]
fn area_cost_without_the_resource_or_a_world_reports_it() {
    assert_eq!(acacia_nav_set_area_cost(0, 3, 1.0), StatusCode::InternalError);
    assert!(acacia_nav_get_area_cost(0, 3).is_nan());

    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_nav_set_area_cost(0, 3, 1.0), StatusCode::ComponentNotFound);
        assert_eq!(peek_last_error(), "NavAreaCosts resource not found");
        assert!(acacia_nav_get_area_cost(0, 3).is_nan());
    })
    .expect("no world is bound");
}
