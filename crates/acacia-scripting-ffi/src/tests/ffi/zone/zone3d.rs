use super::*;
use acacia_core::{AssetId, AssetState, Vector3};
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_zone::ZoneProfile;
use acacia_zone::engine::ZoneProfileHandle;
use acacia_zone::engine::{encode_zone_profile, install_zones};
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
        size: Vector3::ZERO,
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

fn set(entity: FfiEntity, data: FfiZone3D, points: &[Vector3]) -> StatusCode {
    // SAFETY: slice pointer and length come from the same live slice.
    unsafe { acacia_zone3d_set(entity, Some(&data), points.as_ptr(), points.len() as u32) }
}

fn get_points(entity: FfiEntity, expected_rev: u64, cap: usize) -> Result<(Vec<Vector3>, u32), StatusCode> {
    let mut buf = vec![Vector3::ZERO; cap];
    let mut required = 0_u32;
    let ptr = if cap == 0 { null_mut() } else { buf.as_mut_ptr() };
    // SAFETY: `ptr` points to `cap` writable Vector3 slots when `cap > 0`.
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
        assert_eq!(got.size, Vector3::ZERO);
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
            size: Vector3::splat(99.0),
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
        assert_eq!(got_cyl.size, Vector3::ZERO);
        assert_eq!(got_cyl.radius, 2.25);
        assert_eq!(got_cyl.half_height, 4.5);
        assert_eq!(got_cyl.point_count, 0);

        let hull_a = vec![
            Vector3::ZERO,
            Vector3::new(2.0, 0.0, 0.0),
            Vector3::new(0.0, 2.0, 0.0),
            Vector3::new(0.0, 0.0, 2.0),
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
        let mut small = [Vector3::ZERO; 1];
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
                        Vector3::ZERO,
                        Vector3::new(3.0, 0.0, 0.0),
                        Vector3::new(0.0, 3.0, 0.0),
                        Vector3::new(0.0, 0.0, 3.0),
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
            size: Vector3::splat(3.0),
            ..defaults()
        };
        assert_eq!(set(entity, box_data, &[]), StatusCode::Ok);
        let before = get(entity).unwrap();

        // Coplanar 4-point quad
        let coplanar = [
            Vector3::ZERO,
            Vector3::new(1.0, 0.0, 0.0),
            Vector3::new(1.0, 1.0, 0.0),
            Vector3::new(0.0, 1.0, 0.0),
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
                .profile_handle()
                .state()
        })
        .unwrap();
        assert_eq!(state, AssetState::Loaded);

        assert_eq!(set(entity, defaults(), &[]), StatusCode::Ok);
        let cleared = read_world(|w| {
            w.get_component::<Zone3D>(Entity::from(entity))
                .unwrap()
                .profile_handle()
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

/// What a falloff read returns: its status, the keys it copied, how many the
/// curve holds, and its interpolation and extrapolation bytes.
type FalloffRead = (StatusCode, Vec<FfiCurveKey>, u32, [u8; 3]);

fn get_falloff(entity: FfiEntity, cap: usize) -> FalloffRead {
    let mut keys = vec![FfiCurveKey::default(); cap];
    let (mut count, mut sampling) = (0_u32, [9_u8; 3]);
    let ptr = if cap == 0 { null_mut() } else { keys.as_mut_ptr() };
    let [interpolation, pre, post] = &mut sampling;
    // SAFETY: `ptr` points to `cap` writable keys when `cap > 0`.
    let status = unsafe {
        acacia_zone3d_get_falloff(
            entity,
            ptr,
            cap as u32,
            Out::from(&mut count),
            Out::from(interpolation),
            Out::from(pre),
            Out::from(post),
        )
    };
    keys.truncate(count.min(cap as u32) as usize);
    (status, keys, count, sampling)
}

fn set_falloff(entity: FfiEntity, keys: &[FfiCurveKey], sampling: [u8; 3]) -> StatusCode {
    let [interpolation, pre, post] = sampling;
    // SAFETY: slice pointer and length come from the same live slice.
    unsafe { acacia_zone3d_set_falloff(entity, keys.as_ptr(), keys.len() as u32, interpolation, pre, post) }
}

fn key(time: f32, value: f32) -> FfiCurveKey {
    let mut key = FfiCurveKey {
        time,
        ..FfiCurveKey::default()
    };
    key.value.x = value;
    key
}

/// Linear interpolation, clamped before the first key, linear after the last.
const LINEAR_THEN_EXTENDED: [u8; 3] = [1, 0, 4];

#[test]
fn a_3d_zone_falloff_round_trips_as_curve_keys_and_clears_with_no_keys() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = create_zone();
        let (status, keys, count, _) = get_falloff(entity, 0);
        assert_eq!((status, keys.len(), count), (StatusCode::Ok, 0, 0), "linear by default");

        let mut hermite_end = key(1.0, 0.0);
        hermite_end.in_tangent.x = -2.0;
        hermite_end.in_weight = 0.25;
        hermite_end.flags = 1 | (1 << 3);
        let shoulder = [key(0.0, 1.0), key(0.5, 0.25), hermite_end];
        assert_eq!(set_falloff(entity, &shoulder, LINEAR_THEN_EXTENDED), StatusCode::Ok);
        read_world(|world| {
            let zone = world.get_component::<Zone3D>(Entity::from(entity)).unwrap();
            let curve = zone.falloff().unwrap();
            assert_eq!(curve.len(), 3);
            assert_eq!(curve.post_extrapolation(), acacia_curve::CurveExtrapolation::Linear);
            let end = curve.key(2).unwrap();
            assert_eq!(
                (end.in_tangent, end.out_tangent, end.in_weight),
                (Some(-2.0), None, Some(0.25))
            );
        })
        .unwrap();

        let (status, _, count, sampling) = get_falloff(entity, 0);
        assert_eq!(
            status,
            StatusCode::InvalidArgument,
            "a count query reports how many keys it needs"
        );
        assert_eq!((count, sampling), (3, LINEAR_THEN_EXTENDED));
        assert!(peek_last_error().contains("InsufficientCapacity"));
        let (status, keys, _, _) = get_falloff(entity, 3);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(keys, shoulder);

        assert_eq!(set_falloff(entity, &[], [0; 3]), StatusCode::Ok);
        let (status, keys, count, _) = get_falloff(entity, 4);
        assert_eq!((status, keys.len(), count), (StatusCode::Ok, 0, 0));
    });
}

#[test]
fn a_3d_zone_falloff_must_be_a_normalized_curve() {
    let mut world = zone_world();
    enter_world(&mut world, |_| {
        let entity = create_zone();
        let shoulder = [key(0.0, 1.0), key(0.5, 0.25), key(1.0, 0.0)];
        assert_eq!(set_falloff(entity, &shoulder, LINEAR_THEN_EXTENDED), StatusCode::Ok);

        let rejected: [(&[FfiCurveKey], [u8; 3]); 4] = [
            (&[key(0.0, 1.0), key(2.0, 0.0)], LINEAR_THEN_EXTENDED),
            (&[key(0.0, 1.0)], LINEAR_THEN_EXTENDED),
            (&shoulder, [7, 0, 0]),
            (&shoulder, [1, 0, 9]),
        ];
        for (keys, sampling) in rejected {
            assert_eq!(
                set_falloff(entity, keys, sampling),
                StatusCode::InvalidArgument,
                "{sampling:?}"
            );
        }
        let (_, keys, _, _) = get_falloff(entity, 3);
        assert_eq!(keys, shoulder, "a rejected curve changes nothing");

        let (mut count, mut byte) = (0_u32, 0_u8);
        // SAFETY: a null output with no capacity only asks for the count.
        let status = unsafe {
            acacia_zone3d_get_falloff(
                entity,
                null_mut(),
                0,
                Out::null(),
                Out::null(),
                Out::null(),
                Out::null(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument, "the count output is required");
        let missing = acacia_entity_create();
        let [a, b, c] = [&mut 0_u8, &mut 0_u8, &mut byte];
        // SAFETY: as above; the entity carries no zone.
        let status = unsafe {
            acacia_zone3d_get_falloff(
                missing,
                null_mut(),
                0,
                Out::from(&mut count),
                Out::from(a),
                Out::from(b),
                Out::from(c),
            )
        };
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(set_falloff(missing, &[], [0; 3]), StatusCode::ComponentNotFound);
        // SAFETY: a null span with a non-zero count is refused before it is read.
        let status = unsafe { acacia_zone3d_set_falloff(entity, null(), 4, 1, 0, 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
    });
}
