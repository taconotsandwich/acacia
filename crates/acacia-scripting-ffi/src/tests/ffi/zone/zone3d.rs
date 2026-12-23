use super::*;
use acacia_core::AssetId;
use acacia_core::AssetState;
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_zone::ZoneProfile;
use acacia_zone::engine::{encode_zone_profile, install_zones};
use glam::Vec3;
use std::ptr::{null, null_mut};

fn zone_world() -> World {
    let mut world = World::new();
    install_zones(&mut world);
    world
}

fn server_world() -> World {
    let mut world = World::new();
    world.insert_resource(AssetServer::new());
    install_zones(&mut world);
    world
}

fn create_zone() -> FfiEntity {
    let entity = acacia_entity_create();
    write_world(|world| world.add_component(Entity::from(entity), Zone3D::default())).unwrap();
    entity
}

fn defaults() -> FfiZone3D {
    FfiZone3D {
        profile: [0; 16],
        revision: 0,
        size: Vec3::ZERO,
        radius: 0.0,
        half_height: 0.0,
        point_count: 0,
        priority: 0,
        blend_distance: 0.0,
        weight: 1.0,
        layers: 1,
        shape: FfiZoneShape3D::GLOBAL,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        _pad_tail: 0,
    }
}

fn get(entity: FfiEntity) -> Result<FfiZone3D, StatusCode> {
    let mut out = defaults();
    match acacia_zone3d_get(entity, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

fn set(entity: FfiEntity, data: FfiZone3D, points: &[Vec3]) -> StatusCode {
    // SAFETY: slice pointer and length come from the same live slice.
    unsafe { acacia_zone3d_set(entity, Some(&data), points.as_ptr(), points.len() as u32) }
}

fn get_points(entity: FfiEntity, expected_rev: u64, cap: usize) -> Result<(Vec<Vec3>, u32), StatusCode> {
    let mut buf = vec![Vec3::ZERO; cap];
    let mut required = 0_u32;
    let ptr = if cap == 0 { null_mut() } else { buf.as_mut_ptr() };
    // SAFETY: `ptr` points to `cap` writable Vec3 slots when `cap > 0`.
    let status = unsafe { acacia_zone3d_get_points(entity, expected_rev, ptr, cap as u32, Out::from(&mut required)) };
    if status == StatusCode::Ok {
        buf.truncate(required as usize);
        Ok((buf, required))
    } else {
        Err(status)
    }
}

#[test]
fn a_3d_zone_reads_its_authored_fields_with_zeroed_inactive_slots() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = create_zone();

        let got = get(entity).unwrap();
        assert_eq!(got.shape, FfiZoneShape3D::GLOBAL);
        assert_eq!(got.size, Vec3::ZERO);
        assert_eq!(got.radius, 0.0);
        assert_eq!(got.half_height, 0.0);
        assert_eq!(got.point_count, 0);
        assert_eq!(got.weight, 1.0);
        assert_eq!(got.layers, 1);
        assert_ne!(got.revision, 0);
    });
}

#[test]
fn authored_fields_and_hull_points_round_trip_with_revision_check() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = create_zone();

        let cyl = FfiZone3D {
            shape: FfiZoneShape3D::CYLINDER,
            size: Vec3::splat(99.0),
            radius: 2.25,
            half_height: 4.5,
            point_count: 55,
            priority: -2,
            blend_distance: 3.0,
            weight: 0.5,
            layers: 0b11,
            ..defaults()
        };
        assert_eq!(set(entity, cyl, &[]), StatusCode::Ok);
        let got_cyl = get(entity).unwrap();
        assert_eq!(got_cyl.shape, FfiZoneShape3D::CYLINDER);
        assert_eq!(got_cyl.size, Vec3::ZERO);
        assert_eq!(got_cyl.radius, 2.25);
        assert_eq!(got_cyl.half_height, 4.5);
        assert_eq!(got_cyl.point_count, 0);

        let hull_a = vec![
            Vec3::ZERO,
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(0.0, 0.0, 2.0),
        ];
        let hull_hdr = FfiZone3D {
            shape: FfiZoneShape3D::CONVEX_HULL,
            radius: 99.0,
            ..defaults()
        };
        assert_eq!(set(entity, hull_hdr, &hull_a), StatusCode::Ok);
        let header_a = get(entity).unwrap();
        assert_eq!(header_a.shape, FfiZoneShape3D::CONVEX_HULL);
        assert_eq!(header_a.radius, 0.0);
        assert_eq!(header_a.point_count, 4);

        let mut required = 0_u32;
        let mut small = [Vec3::ZERO; 1];
        // SAFETY: `small` has 1 writable slot.
        let short_status = unsafe {
            acacia_zone3d_get_points(
                entity,
                header_a.revision,
                small.as_mut_ptr(),
                1,
                Out::from(&mut required),
            )
        };
        assert_eq!(short_status, StatusCode::InvalidArgument);
        assert_eq!(required, 4);
        assert!(peek_last_error().contains("InsufficientCapacity"));

        // Concurrent direct Rust edit invalidates old expected revision cleanly.
        write_world(|w| {
            w.get_component_mut::<Zone3D>(Entity::from(entity))
                .unwrap()
                .set_shape(ZoneShape3D::ConvexHull {
                    points: vec![
                        Vec3::ZERO,
                        Vec3::new(3.0, 0.0, 0.0),
                        Vec3::new(0.0, 3.0, 0.0),
                        Vec3::new(0.0, 0.0, 3.0),
                    ],
                });
        });
        assert_eq!(
            get_points(entity, header_a.revision, 4),
            Err(StatusCode::InvalidArgument)
        );

        let header_b = get(entity).unwrap();
        assert_ne!(header_b.revision, header_a.revision);
        assert_eq!(get_points(entity, header_b.revision, 4).unwrap().0.len(), 4);
    });
}

#[test]
fn invalid_3d_fields_and_coplanar_hulls_are_refused_without_mutation() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = create_zone();

        let box_data = FfiZone3D {
            shape: FfiZoneShape3D::BOX,
            size: Vec3::splat(3.0),
            ..defaults()
        };
        assert_eq!(set(entity, box_data, &[]), StatusCode::Ok);
        let before = get(entity).unwrap();

        // Coplanar 4-point quad
        let coplanar = [
            Vec3::ZERO,
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ];
        let hull_hdr = FfiZone3D {
            shape: FfiZoneShape3D::CONVEX_HULL,
            ..defaults()
        };
        assert_eq!(set(entity, hull_hdr, &coplanar), StatusCode::InvalidArgument);
        assert_eq!(get(entity).unwrap(), before);

        // Zero cylinder half_height
        assert_eq!(
            set(
                entity,
                FfiZone3D {
                    shape: FfiZoneShape3D::CYLINDER,
                    radius: 1.0,
                    half_height: 0.0,
                    ..defaults()
                },
                &[]
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(get(entity).unwrap(), before);
    });
}

#[test]
fn missing_component_and_null_pointers_are_reported() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let bare = acacia_entity_create();
        assert_eq!(get(bare), Err(StatusCode::ComponentNotFound));
        assert_eq!(set(bare, defaults(), &[]), StatusCode::ComponentNotFound);

        let entity = create_zone();
        assert_eq!(acacia_zone3d_get(entity, Out::null()), StatusCode::InvalidArgument);
        let null_data = {
            // SAFETY: intentionally passing null data pointer for validation test.
            unsafe { acacia_zone3d_set(entity, None, null(), 0) }
        };
        assert_eq!(null_data, StatusCode::InvalidArgument);
    });
}

#[test]
fn a_new_profile_starts_loading_through_the_asset_server_and_keeps_id_without_one() {
    let mut world = server_world();
    let next_id = AssetId::new();
    let empty = encode_zone_profile(&ZoneProfile::default()).unwrap();
    let loaded = world
        .resource::<AssetServer>()
        .load_from_bytes::<ZoneProfile>(next_id, &empty);
    assert_eq!(loaded.state(), AssetState::Loaded);
    enter_world(&mut world, |_| {
        let entity = create_zone();
        assert_eq!(
            set(
                entity,
                FfiZone3D {
                    profile: *acacia_core::engine::asset_id_as_bytes(&next_id),
                    ..defaults()
                },
                &[],
            ),
            StatusCode::Ok
        );
        let state = read_world(|w| {
            w.get_component::<Zone3D>(Entity::from(entity))
                .unwrap()
                .profile()
                .state()
        })
        .unwrap();
        assert_eq!(state, AssetState::Loaded);

        assert_eq!(set(entity, defaults(), &[]), StatusCode::Ok);
        let cleared = read_world(|w| {
            w.get_component::<Zone3D>(Entity::from(entity))
                .unwrap()
                .profile()
                .state()
        })
        .unwrap();
        assert_eq!(cleared, AssetState::NotLoaded);
    });

    let mut bare_world = zone_world();
    enter_world(&mut bare_world, |_| {
        let e2 = create_zone();
        let next_id = AssetId::new();
        assert_eq!(
            set(
                e2,
                FfiZone3D {
                    profile: *acacia_core::engine::asset_id_as_bytes(&next_id),
                    ..defaults()
                },
                &[],
            ),
            StatusCode::Ok
        );
        let id = read_world(|w| w.get_component::<Zone3D>(Entity::from(e2)).unwrap().profile().id()).unwrap();
        assert_eq!(id, next_id);
    });
}
