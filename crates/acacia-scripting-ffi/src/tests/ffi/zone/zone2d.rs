use super::*;
use acacia_core::{AssetId, AssetState, Vector2};
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_zone::ZoneProfile;
use acacia_zone::engine::{encode_zone_profile, install_zones};
use std::ptr::{null, null_mut};

fn zone_world() -> World {
    let mut world = World::new();
    install_zones(&mut world);
    world
}

fn create_zone() -> FfiEntity {
    let entity = acacia_entity_create();
    write_world(|world| world.add_component(Entity::from(entity), Zone2D::default())).unwrap();
    entity
}

fn defaults() -> FfiZone2D {
    FfiZone2D {
        profile: [0; 16],
        revision: 0,
        size: Vector2::ZERO.to_glam(),
        radius: 0.0,
        half_height: 0.0,
        point_count: 0,
        priority: 0,
        blend_distance: 0.0,
        weight: 1.0,
        layers: 1,
        shape: FfiZoneShape2D::GLOBAL,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

fn get(entity: FfiEntity) -> Result<FfiZone2D, StatusCode> {
    let mut out = defaults();
    match acacia_zone2d_get(entity, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

fn set(entity: FfiEntity, data: FfiZone2D, points: &[Vector2]) -> StatusCode {
    // SAFETY: slice pointer and length come from the same live slice.
    unsafe { acacia_zone2d_set(entity, Some(&data), points.as_ptr(), points.len() as u32) }
}

fn get_points(entity: FfiEntity, expected_rev: u64, cap: usize) -> Result<(Vec<Vector2>, u32), StatusCode> {
    let mut buf = vec![Vector2::ZERO; cap];
    let mut required = 0_u32;
    let ptr = if cap == 0 { null_mut() } else { buf.as_mut_ptr() };
    // SAFETY: `ptr` points to `cap` writable Vector2 slots when `cap > 0`.
    let status = unsafe { acacia_zone2d_get_points(entity, expected_rev, ptr, cap as u32, Out::from(&mut required)) };
    if status == StatusCode::Ok {
        buf.truncate(required as usize);
        Ok((buf, required))
    } else {
        Err(status)
    }
}

#[test]
fn a_2d_zone_reads_its_authored_fields_with_zeroed_inactive_slots() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = create_zone();

        let got = get(entity).unwrap();
        assert_eq!(got.shape, FfiZoneShape2D::GLOBAL);
        assert_eq!(got.size, Vector2::ZERO.to_glam());
        assert_eq!(got.radius, 0.0);
        assert_eq!(got.half_height, 0.0);
        assert_eq!(got.point_count, 0);
        assert_eq!(got.weight, 1.0);
        assert_eq!(got.layers, 1);
        assert_ne!(got.revision, 0);
    });
}

#[test]
fn authored_fields_and_polygon_points_round_trip_with_revision_check() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = create_zone();

        // Inactive header fields are ignored when setting Rect, and zeroed back on Get.
        let rect = FfiZone2D {
            shape: FfiZoneShape2D::RECT,
            size: Vector2::new(6.0, 2.5).to_glam(),
            radius: 99.0,
            half_height: 88.0,
            point_count: 77,
            priority: 4,
            blend_distance: 1.5,
            weight: 0.75,
            layers: 0b1010,
            ..defaults()
        };
        assert_eq!(set(entity, rect, &[]), StatusCode::Ok);
        let got_rect = get(entity).unwrap();
        assert_eq!(got_rect.shape, FfiZoneShape2D::RECT);
        assert_eq!(got_rect.size, Vector2::new(6.0, 2.5).to_glam());
        assert_eq!(got_rect.radius, 0.0);
        assert_eq!(got_rect.half_height, 0.0);
        assert_eq!(got_rect.point_count, 0);

        // Polygon stores copied points and reports exact count + atomic revision.
        let poly_a = vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(3.0, 0.0),
            Vector2::new(3.0, 2.0),
            Vector2::new(0.0, 2.0),
        ];
        let poly_data = FfiZone2D {
            shape: FfiZoneShape2D::POLYGON,
            size: Vector2::new(10.0, 10.0).to_glam(),
            ..defaults()
        };
        assert_eq!(set(entity, poly_data, &poly_a), StatusCode::Ok);
        let header_a = get(entity).unwrap();
        assert_eq!(header_a.shape, FfiZoneShape2D::POLYGON);
        assert_eq!(header_a.size, Vector2::ZERO.to_glam());
        assert_eq!(header_a.point_count, 4);

        // Short buffer returns InsufficientCapacity and writes required length.
        let mut required = 0_u32;
        let mut small = [Vector2::ZERO; 2];
        // SAFETY: `small` has 2 writable slots.
        let short_status = unsafe {
            acacia_zone2d_get_points(
                entity,
                header_a.revision,
                small.as_mut_ptr(),
                2,
                Out::from(&mut required),
            )
        };
        assert_eq!(short_status, StatusCode::InvalidArgument);
        assert_eq!(required, 4);
        assert!(peek_last_error().contains("InsufficientCapacity"));

        let (pts, req) = get_points(entity, header_a.revision, 4).unwrap();
        assert_eq!(req, 4);
        assert_eq!(pts, poly_a);

        // Concurrent A -> B -> A change bumps revision so old expected_revision fails atomically.
        let poly_b = vec![Vector2::ZERO, Vector2::new(1.0, 0.0), Vector2::new(0.0, 1.0)];
        assert_eq!(set(entity, poly_data, &poly_b), StatusCode::Ok);
        assert_eq!(set(entity, poly_data, &poly_a), StatusCode::Ok);
        assert_eq!(
            get_points(entity, header_a.revision, 4),
            Err(StatusCode::InvalidArgument)
        );

        let header_a2 = get(entity).unwrap();
        assert_ne!(header_a2.revision, header_a.revision);
        assert_eq!(get_points(entity, header_a2.revision, 4).unwrap().0, poly_a);
    });
}

#[test]
fn invalid_2d_fields_and_shapes_are_refused_without_mutation() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = create_zone();

        let baseline = FfiZone2D {
            shape: FfiZoneShape2D::CAPSULE,
            radius: 1.5,
            half_height: 2.0,
            priority: 3,
            ..defaults()
        };
        assert_eq!(set(entity, baseline, &[]), StatusCode::Ok);
        let before = get(entity).unwrap();

        // Undefined tag
        let mut bad = FfiZone2D {
            shape: FfiZoneShape2D(9),
            ..baseline
        };
        assert_eq!(set(entity, bad, &[]), StatusCode::InvalidArgument);
        assert_eq!(get(entity).unwrap(), before);

        // Zero rect size
        bad = FfiZone2D {
            shape: FfiZoneShape2D::RECT,
            size: Vector2::new(1.0, 0.0).to_glam(),
            ..baseline
        };
        assert_eq!(set(entity, bad, &[]), StatusCode::InvalidArgument);
        assert_eq!(get(entity).unwrap(), before);

        // Points passed with non-polygon shape
        assert_eq!(set(entity, baseline, &[Vector2::ZERO]), StatusCode::InvalidArgument);
        assert_eq!(get(entity).unwrap(), before);

        // Self-intersecting bowtie polygon
        let bowtie = [
            Vector2::new(0.0, 0.0),
            Vector2::new(2.0, 2.0),
            Vector2::new(2.0, 0.0),
            Vector2::new(0.0, 2.0),
        ];
        let poly_hdr = FfiZone2D {
            shape: FfiZoneShape2D::POLYGON,
            ..defaults()
        };
        assert_eq!(set(entity, poly_hdr, &bowtie), StatusCode::InvalidArgument);
        assert_eq!(get(entity).unwrap(), before);

        // Invalid weight / blend distance
        bad = FfiZone2D {
            weight: 1.1,
            ..baseline
        };
        assert_eq!(set(entity, bad, &[]), StatusCode::InvalidArgument);
        bad = FfiZone2D {
            blend_distance: -0.1,
            ..baseline
        };
        assert_eq!(set(entity, bad, &[]), StatusCode::InvalidArgument);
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
        assert_eq!(acacia_zone2d_get(entity, Out::null()), StatusCode::InvalidArgument);
        let null_data = {
            // SAFETY: intentionally passing null data pointer for argument validation test.
            unsafe { acacia_zone2d_set(entity, None, null(), 0) }
        };
        assert_eq!(null_data, StatusCode::InvalidArgument);
        let null_pts = {
            // SAFETY: intentionally passing null points pointer with non-zero count.
            unsafe {
                acacia_zone2d_set(
                    entity,
                    Some(&FfiZone2D {
                        shape: FfiZoneShape2D::POLYGON,
                        ..defaults()
                    }),
                    null(),
                    3,
                )
            }
        };
        assert_eq!(null_pts, StatusCode::InvalidArgument);
    });
}

#[test]
fn a_new_2d_zone_profile_starts_loading_through_the_asset_server() {
    let mut world = zone_world();
    world.insert_resource(AssetServer::new());
    install_zones(&mut world);
    let next_id = AssetId::new();
    let empty = encode_zone_profile(&ZoneProfile::default()).unwrap();
    let loaded = world
        .resource::<AssetServer>()
        .load_from_bytes::<ZoneProfile>(next_id, &empty);
    assert_eq!(loaded.state(), AssetState::Loaded);
    enter_world(&mut world, |_| {
        let entity = create_zone();

        let next = FfiZone2D {
            profile: *acacia_core::engine::asset_id_as_bytes(&next_id),
            ..defaults()
        };
        assert_eq!(set(entity, next, &[]), StatusCode::Ok);
        let state = read_world(|w| {
            w.get_component::<Zone2D>(Entity::from(entity))
                .unwrap()
                .profile()
                .state()
        })
        .unwrap();
        assert_eq!(state, AssetState::Loaded);

        assert_eq!(set(entity, defaults(), &[]), StatusCode::Ok);
        let cleared = read_world(|w| {
            w.get_component::<Zone2D>(Entity::from(entity))
                .unwrap()
                .profile()
                .state()
        })
        .unwrap();
        assert_eq!(cleared, AssetState::NotLoaded);
    });
}

fn falloff_keys(entity: FfiEntity) -> (StatusCode, Vec<FfiCurveKey>, [u8; 3]) {
    let (mut count, mut sampling) = (0_u32, [0_u8; 3]);
    let [interpolation, pre, post] = &mut sampling;
    // SAFETY: a null output with no capacity only asks for the count.
    let status = unsafe {
        acacia_zone2d_get_falloff(
            entity,
            null_mut(),
            0,
            Out::from(&mut count),
            Out::from(&mut *interpolation),
            Out::from(&mut *pre),
            Out::from(&mut *post),
        )
    };
    if count == 0 {
        return (status, Vec::new(), sampling);
    }
    let mut keys = vec![FfiCurveKey::default(); count as usize];
    // SAFETY: `keys` holds `count` writable keys.
    let status = unsafe {
        acacia_zone2d_get_falloff(
            entity,
            keys.as_mut_ptr(),
            count,
            Out::from(&mut count),
            Out::from(interpolation),
            Out::from(pre),
            Out::from(post),
        )
    };
    (status, keys, sampling)
}

#[test]
fn a_2d_zone_falloff_round_trips_as_curve_keys_and_rejects_curves_that_are_not_normalized() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = create_zone();
        assert_eq!(falloff_keys(entity), (StatusCode::Ok, Vec::new(), [0; 3]));

        let key = |time: f32, value: f32, tangent: f32| {
            let mut key = FfiCurveKey {
                time,
                flags: 0b11,
                ..FfiCurveKey::default()
            };
            key.value.x = value;
            key.in_tangent.x = tangent;
            key.out_tangent.x = tangent;
            key
        };
        let hermite = [key(0.0, 1.0, -0.5), key(1.0, 0.0, -2.0)];
        // SAFETY: slice pointer and length come from the same live slice.
        let status = unsafe { acacia_zone2d_set_falloff(entity, hermite.as_ptr(), 2, 3, 2, 0) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(falloff_keys(entity), (StatusCode::Ok, hermite.to_vec(), [3, 2, 0]));

        let stretched = [key(0.0, 1.0, 0.0), key(2.0, 0.0, 0.0)];
        // SAFETY: as above.
        let status = unsafe { acacia_zone2d_set_falloff(entity, stretched.as_ptr(), 2, 3, 0, 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(falloff_keys(entity), (StatusCode::Ok, hermite.to_vec(), [3, 2, 0]));

        // SAFETY: no keys clears the curve.
        let status = unsafe { acacia_zone2d_set_falloff(entity, null(), 0, 0, 0, 0) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(falloff_keys(entity).1, Vec::new());
    });
}
