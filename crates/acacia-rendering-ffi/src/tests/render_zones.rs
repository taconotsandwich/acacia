#[cfg(feature = "dimension-2d")]
use acacia_core::Vector2;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::*;

#[test]
fn render_zones_get_rejects_null_pointers_and_reports_absent_zones() {
    let mut has_zones = 1_u8;
    let mut dim = 1_u8;
    let mut has_anchor = 1_u8;
    let mut anchor = FfiEntity(9);
    let mut query = 9_u64;

    assert_eq!(
        acacia_render_zones_get(
            Out::null(),
            Out::from(&mut dim),
            Out::from(&mut has_anchor),
            Out::from(&mut anchor),
            Out::from(&mut query),
        ),
        StatusCode::InvalidArgument
    );

    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_render_zones_get(
                Out::from(&mut has_zones),
                Out::from(&mut dim),
                Out::from(&mut has_anchor),
                Out::from(&mut anchor),
                Out::from(&mut query),
            ),
            StatusCode::Ok
        );
        assert_eq!(has_zones, 0);
        assert_eq!(dim, 0);
        assert_eq!(has_anchor, 0);
        assert_eq!(anchor, FfiEntity(0));
        assert_eq!(query, 0);
    })
    .expect("world bound");
}

#[cfg(feature = "dimension-3d")]
#[test]
fn render_zones_get_returns_live_3d_query_and_anchor_handle() {
    use acacia_zone::engine::{install_zones, prepare_zones, query_zones_3d};
    use acacia_zone::{ZoneLayerMask, ZoneQuery};
    use glam::Vec3;

    let mut world = World::new();
    let anchor_entity = world.spawn();
    install_zones(&mut world);
    prepare_zones(&mut world);
    let q = query_zones_3d(&world, Vec3::new(1.0, 2.0, 3.0), ZoneLayerMask::new(0b101)).unwrap();
    let expected_rev = q.snapshot_revision();
    world.insert_resource(CurrentRenderZones {
        query: ZoneQuery::Query3D(q),
        anchor: Some(anchor_entity),
    });

    enter_world(&mut world, |_| {
        let mut has_zones = 0_u8;
        let mut dim = 0_u8;
        let mut has_anchor = 0_u8;
        let mut anchor = FfiEntity(0);
        let mut query_handle = 0_u64;
        assert_eq!(
            acacia_render_zones_get(
                Out::from(&mut has_zones),
                Out::from(&mut dim),
                Out::from(&mut has_anchor),
                Out::from(&mut anchor),
                Out::from(&mut query_handle),
            ),
            StatusCode::Ok
        );
        assert_eq!(has_zones, 1);
        assert_eq!(dim, 2);
        assert_eq!(has_anchor, 1);
        assert_eq!(acacia_core::Entity::from(anchor), anchor_entity);
        assert_ne!(query_handle, 0);

        let mut info = acacia_scripting_core::FfiZoneQuery3DInfo {
            snapshot_revision: 0,
            point: Vector3::ZERO,
            layers: 0,
        };
        assert_eq!(
            zone_queries::acacia_zone_query3d_info(query_handle, Out::from(&mut info)),
            StatusCode::Ok
        );
        assert_eq!(info.snapshot_revision, expected_rev);
        assert_eq!(info.point, Vector3::new(1.0, 2.0, 3.0));
        assert_eq!(info.layers, 0b101);
        assert_eq!(zone_queries::acacia_zone_query3d_release(query_handle), StatusCode::Ok);
    })
    .expect("world bound");
}

#[cfg(feature = "dimension-2d")]
#[test]
fn render_zones_get_returns_live_2d_query_without_anchor() {
    use acacia_zone::engine::{install_zones, prepare_zones, query_zones_2d};
    use acacia_zone::{ZoneLayerMask, ZoneQuery};
    use glam::Vec2;

    let mut world = World::new();
    install_zones(&mut world);
    prepare_zones(&mut world);
    let q = query_zones_2d(&world, Vec2::new(-4.0, 8.0), ZoneLayerMask::new(0b11)).unwrap();
    let expected_rev = q.snapshot_revision();
    world.insert_resource(CurrentRenderZones {
        query: ZoneQuery::Query2D(q),
        anchor: None,
    });

    enter_world(&mut world, |_| {
        let mut has_zones = 0_u8;
        let mut dim = 0_u8;
        let mut has_anchor = 1_u8;
        let mut anchor = FfiEntity(99);
        let mut query_handle = 0_u64;
        assert_eq!(
            acacia_render_zones_get(
                Out::from(&mut has_zones),
                Out::from(&mut dim),
                Out::from(&mut has_anchor),
                Out::from(&mut anchor),
                Out::from(&mut query_handle),
            ),
            StatusCode::Ok
        );
        assert_eq!(has_zones, 1);
        assert_eq!(dim, 1);
        assert_eq!(has_anchor, 0);
        assert_eq!(anchor, FfiEntity(0));
        assert_ne!(query_handle, 0);

        let mut info = acacia_scripting_core::FfiZoneQuery2DInfo {
            snapshot_revision: 0,
            point: Vector2::ZERO,
            layers: 0,
            _pad0: 0,
        };
        assert_eq!(
            zone_queries::acacia_zone_query2d_info(query_handle, Out::from(&mut info)),
            StatusCode::Ok
        );
        assert_eq!(info.snapshot_revision, expected_rev);
        assert_eq!(info.point, Vector2::new(-4.0, 8.0));
        assert_eq!(info.layers, 0b11);
        assert_eq!(zone_queries::acacia_zone_query2d_release(query_handle), StatusCode::Ok);
    })
    .expect("world bound");
}
