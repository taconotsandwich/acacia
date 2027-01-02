#[cfg(feature = "dimension-2d")]
use acacia_core::Vector2;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::EntityBits;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_zone::engine::ZoneProfileHandle;
#[cfg(feature = "dimension-3d")]
use std::mem::size_of;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_benchmark_support::refusing_allocations_over;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::AssetId;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::SettingSchema;
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::FfiZoneHit;
use acacia_scripting_core::StatusCode;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_zone::ZoneOverrideRegistry;

#[cfg(feature = "dimension-2d")]
use super::hits::acacia_zone_query2d_hits;
#[cfg(feature = "dimension-3d")]
use super::hits::acacia_zone_query3d_hits;
use super::*;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn read_bytes(mut call: impl FnMut(*mut u8, u32, Out<'_, u32>) -> StatusCode) -> Result<Vec<u8>, StatusCode> {
    let mut required = 0_u32;
    let first = call(std::ptr::null_mut(), 0, Out::from(&mut required));
    if first != StatusCode::Ok && !(first == StatusCode::InvalidArgument && required > 0) {
        return Err(first);
    }
    let mut buf = vec![0_u8; required as usize];
    let second = call(buf.as_mut_ptr(), required, Out::from(&mut required));
    if second != StatusCode::Ok {
        return Err(second);
    }
    Ok(buf)
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn scalar_schema(type_name: &str, mode: acacia_zone::ZoneResolveMode) -> Vec<u8> {
    let schema = SettingSchema::new(
        type_name.into(),
        vec![
            acacia_core::SettingField::new(
                "gain".into(),
                acacia_core::SettingValueKind::F32,
                acacia_core::SettingValue::F32(1.0),
                acacia_core::SettingBlend::Lerp,
                "Gain".into(),
                String::new(),
                None,
                Vec::new(),
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
            acacia_core::SettingField::new(
                "tag".into(),
                acacia_core::SettingValueKind::I32,
                acacia_core::SettingValue::I32(0),
                acacia_core::SettingBlend::Step,
                "Tag".into(),
                String::new(),
                None,
                Vec::new(),
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
        ],
    )
    .unwrap();
    let val = acacia_binary::to_value(acacia_zone::__private::SchemaBody::new(&schema, mode)).unwrap();
    acacia_binary::binary_value::encode(&val).unwrap()
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn scalar_block_bytes(gain: f32, tag: i32) -> Vec<u8> {
    use acacia_binary::{Table, Value};
    let fields = Value::Array(vec![
        Value::Table(Table::from([
            ("name".into(), Value::String("gain".into())),
            ("overrides".into(), Value::Boolean(true)),
            ("value".into(), Value::Float(f64::from(gain))),
        ])),
        Value::Table(Table::from([
            ("name".into(), Value::String("tag".into())),
            ("overrides".into(), Value::Boolean(true)),
            ("value".into(), Value::Integer(i64::from(tag))),
        ])),
    ]);
    acacia_binary::binary_value::encode(&fields).unwrap()
}

#[test]
fn query_buffer_create_reserve_info_and_release_work_without_dimensions() {
    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_zone_prepare(), StatusCode::Ok);

        let mut buf = 0_u64;
        assert_eq!(acacia_zone_query_buffer_create(4, Out::from(&mut buf)), StatusCode::Ok);
        assert_ne!(buf, 0);

        let mut cap = 0_u32;
        assert_eq!(acacia_zone_query_buffer_info(buf, Out::from(&mut cap)), StatusCode::Ok);
        assert!(cap >= 4);

        assert_eq!(acacia_zone_query_buffer_reserve(buf, 16), StatusCode::Ok);
        assert_eq!(acacia_zone_query_buffer_info(buf, Out::from(&mut cap)), StatusCode::Ok);
        assert!(cap >= 16);

        assert_eq!(acacia_zone_query_buffer_release(buf), StatusCode::Ok);
        assert_eq!(acacia_zone_query_buffer_release(buf), StatusCode::InvalidHandle);
        assert_eq!(
            acacia_zone_query_buffer_info(buf, Out::from(&mut cap)),
            StatusCode::InvalidHandle
        );
    })
    .expect("world bound");
}

#[test]
fn a_zone_query_call_that_panics_keeps_the_handles_already_given_out() {
    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_zone_prepare(), StatusCode::Ok);
        let mut buf = 0_u64;
        assert_eq!(acacia_zone_query_buffer_create(4, Out::from(&mut buf)), StatusCode::Ok);

        assert_eq!(
            acacia_ffi_abi::guard(|| with_query_host(|_, _| panic!("a zone query call panics"))),
            StatusCode::InternalError
        );

        assert_eq!(acacia_zone_query_buffer_release(buf), StatusCode::Ok);
    })
    .expect("world bound");
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn query_buffer_capacities_the_allocator_refuses_fail_and_keep_the_buffer() {
    const REFUSED: u32 = 1 << 20;
    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_zone_prepare(), StatusCode::Ok);

        let mut buf = 0_u64;
        let created = refusing_allocations_over(REFUSED as usize, || {
            acacia_zone_query_buffer_create(REFUSED, Out::from(&mut buf))
        });
        assert_eq!(created, StatusCode::InvalidArgument);
        assert!(peek_last_error().contains("InvalidValue"), "{}", peek_last_error());
        assert_eq!(buf, 0);

        assert_eq!(acacia_zone_query_buffer_create(2, Out::from(&mut buf)), StatusCode::Ok);
        let reserved = refusing_allocations_over(REFUSED as usize, || acacia_zone_query_buffer_reserve(buf, REFUSED));
        assert_eq!(reserved, StatusCode::InvalidArgument);
        assert!(peek_last_error().contains("InvalidValue"), "{}", peek_last_error());
        let mut cap = 0_u32;
        assert_eq!(acacia_zone_query_buffer_info(buf, Out::from(&mut cap)), StatusCode::Ok);
        assert_eq!(cap, 2);

        assert_eq!(acacia_zone_query_buffer_reserve(buf, 16), StatusCode::Ok);
        assert_eq!(acacia_zone_query_buffer_info(buf, Out::from(&mut cap)), StatusCode::Ok);
        assert!(cap >= 16);
        assert_eq!(acacia_zone_query_buffer_release(buf), StatusCode::Ok);
    })
    .expect("world bound");
}

#[cfg(feature = "dimension-2d")]
#[test]
fn snapshot2d_buffer_lease_and_snapshot_isolation_work_across_ffi() {
    use acacia_ecs::WorldTransform2D;
    use acacia_loader::Handle;
    use acacia_zone::engine::insert_zone_override;
    use acacia_zone::{Zone2D, ZoneProfile, ZoneShape2D};

    let mut world = World::new();
    enter_world(&mut world, |scope| {
        assert_eq!(crate::ffi::zone_schema::acacia_zone_install(), StatusCode::Ok);
        let schema = scalar_schema("ffi.test.Gain2D", acacia_zone::ZoneResolveMode::Ordered);
        let mut batch = 0_u64;
        let owner = b"ffi-query-2d";
        let mut binding = 0_u64;
        // SAFETY: owner and schema point to valid slices for the duration of registration calls.
        unsafe {
            assert_eq!(
                crate::ffi::zone_schema::acacia_zone_registry_begin_registration(
                    owner.as_ptr(),
                    owner.len() as u32,
                    Out::from(&mut batch),
                ),
                StatusCode::Ok
            );
            assert_eq!(
                crate::ffi::zone_schema::acacia_zone_registry_register(
                    batch,
                    schema.as_ptr(),
                    schema.len() as u32,
                    Out::from(&mut binding),
                ),
                StatusCode::Ok
            );
        }
        assert_eq!(
            crate::ffi::zone_schema::acacia_zone_registry_commit_registration(batch),
            StatusCode::Ok
        );

        let (zone_entity, zone_profile) = scope.with_mut(|world| {
            let reg = world.resource::<ZoneOverrideRegistry>();
            let rust_binding = acacia_zone::engine::bind_zone_type(&reg, "ffi.test.Gain2D").unwrap();
            let block = rust_binding
                .decode_block(scalar_block_bytes(4.0, 7).as_slice())
                .unwrap();
            drop(reg);
            let mut authored = ZoneProfile::default();
            insert_zone_override(&mut authored, &rust_binding, block).unwrap();
            let profile = Handle::new(AssetId::new());
            assert!(acacia_loader::engine::handle_set_loading(&profile));
            assert!(acacia_loader::engine::handle_set_loaded(&profile, authored));

            let e = world.spawn();
            world.add_component(
                e,
                Zone2D::default()
                    .with_shape(ZoneShape2D::Circle { radius: 3.0 })
                    .with_profile_handle(profile.clone()),
            );
            world.add_component(e, WorldTransform2D::identity());
            (e, profile.id())
        });

        let mut snap0 = 0_u64;
        assert_eq!(acacia_zone_snapshot2d_acquire(Out::from(&mut snap0)), StatusCode::Ok);
        let mut info0 = FfiZoneSnapshotInfo {
            revision: 99,
            zone_count: 99,
            _pad0: 0,
        };
        assert_eq!(
            acacia_zone_snapshot2d_info(snap0, Out::from(&mut info0)),
            StatusCode::Ok
        );
        assert_eq!(info0.zone_count, 0);

        assert_eq!(acacia_zone_prepare(), StatusCode::Ok);
        let mut snap1 = 0_u64;
        assert_eq!(acacia_zone_snapshot2d_acquire(Out::from(&mut snap1)), StatusCode::Ok);
        let mut info1 = FfiZoneSnapshotInfo {
            revision: 0,
            zone_count: 0,
            _pad0: 0,
        };
        assert_eq!(
            acacia_zone_snapshot2d_info(snap1, Out::from(&mut info1)),
            StatusCode::Ok
        );
        assert!(info1.revision > info0.revision);
        assert_eq!(info1.zone_count, 1);

        let mut tiny_buf = 0_u64;
        assert_eq!(
            acacia_zone_query_buffer_create(0, Out::from(&mut tiny_buf)),
            StatusCode::Ok
        );
        let mut q_err = 0_u64;
        assert_eq!(
            acacia_zone_snapshot2d_query_into(snap1, Vec2::ZERO, u32::MAX, tiny_buf, Out::from(&mut q_err)),
            StatusCode::InvalidArgument
        );

        assert_eq!(acacia_zone_query_buffer_reserve(tiny_buf, 4), StatusCode::Ok);
        let mut leased_q = 0_u64;
        assert_eq!(
            acacia_zone_snapshot2d_query_into(snap1, Vec2::ZERO, u32::MAX, tiny_buf, Out::from(&mut leased_q)),
            StatusCode::Ok
        );
        // Re-using, reserving, or releasing leased buffer must fail until query releases.
        assert_eq!(
            acacia_zone_query_buffer_reserve(tiny_buf, 8),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_zone_query_buffer_release(tiny_buf), StatusCode::InvalidArgument);

        let mut q_info = FfiZoneQuery2DInfo {
            snapshot_revision: 0,
            point: Vector2::ZERO,
            layers: 0,
            _pad0: 0,
        };
        assert_eq!(
            acacia_zone_query2d_info(leased_q, Out::from(&mut q_info)),
            StatusCode::Ok
        );
        assert_eq!(q_info.snapshot_revision, info1.revision);
        assert_eq!(q_info.layers, u32::MAX);

        let mut total = 0_u32;
        let mut hits = [FfiZoneHit {
            source: acacia_scripting_core::ffi::access::ffi_entity(acacia_core::Entity::PLACEHOLDER),
            profile_id: [0; 16],
            factor: 0.0,
            priority: -1,
            is_global: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
        }; 2];
        // SAFETY: hits is writable for its two elements.
        let status = unsafe { acacia_zone_query2d_hits(leased_q, hits.as_mut_ptr(), 2, Out::from(&mut total)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(total, 1);
        assert_eq!(
            hits[0].source,
            acacia_scripting_core::ffi::access::ffi_entity(zone_entity)
        );
        assert_eq!(hits[0].profile_id, *zone_profile.value().as_bytes());
        assert_eq!((hits[0].priority, hits[0].is_global, hits[0].factor), (0, 0, 1.0));
        assert_eq!(hits[1].priority, -1, "nothing is written past the hits");

        let base = scalar_block_bytes(0.0, 0);
        // SAFETY: base points to a valid encoded block and read_bytes provides a sized output buffer.
        let resolved_bytes = unsafe {
            read_bytes(|out_ptr, cap, req| {
                acacia_zone_query2d_resolve(
                    leased_q,
                    binding,
                    base.as_ptr(),
                    base.len() as u32,
                    std::ptr::null(),
                    0,
                    out_ptr,
                    cap,
                    req,
                )
            })
        }
        .unwrap();
        let resolved_val = scope.with_mut(|world| {
            let reg = world.resource::<ZoneOverrideRegistry>();
            let rust_binding = acacia_zone::engine::bind_zone_type(&reg, "ffi.test.Gain2D").unwrap();
            rust_binding.decode_block(resolved_bytes.as_slice()).unwrap()
        });
        assert_eq!(
            resolved_val.get("gain").unwrap().value,
            acacia_core::SettingValue::F32(4.0)
        );
        assert_eq!(
            resolved_val.get("tag").unwrap().value,
            acacia_core::SettingValue::I32(7)
        );

        assert_eq!(acacia_zone_query2d_release(leased_q), StatusCode::Ok);
        assert_eq!(acacia_zone_query_buffer_release(tiny_buf), StatusCode::Ok);
        assert_eq!(acacia_zone_snapshot2d_release(snap0), StatusCode::Ok);
        assert_eq!(acacia_zone_snapshot2d_release(snap1), StatusCode::Ok);
    })
    .expect("world bound");
}

#[cfg(feature = "dimension-3d")]
#[test]
fn query3d_normalized_contributions_and_eligibility_mask_match_rust_core() {
    use acacia_ecs::WorldTransform3D;
    use acacia_loader::Handle;
    use acacia_zone::engine::insert_zone_override;
    use acacia_zone::{Zone3D, ZoneProfile, ZoneShape3D};

    assert_eq!(size_of::<acacia_scripting_core::FfiZoneContributionHeader>(), 56);

    let mut world = World::new();
    enter_world(&mut world, |scope| {
        assert_eq!(crate::ffi::zone_schema::acacia_zone_install(), StatusCode::Ok);
        let schema = scalar_schema("ffi.test.GainNorm3D", acacia_zone::ZoneResolveMode::Normalized);
        let mut batch = 0_u64;
        let owner = b"ffi-query-3d";
        let mut binding = 0_u64;
        // SAFETY: owner and schema point to valid slices for the duration of registration calls.
        unsafe {
            assert_eq!(
                crate::ffi::zone_schema::acacia_zone_registry_begin_registration(
                    owner.as_ptr(),
                    owner.len() as u32,
                    Out::from(&mut batch),
                ),
                StatusCode::Ok
            );
            assert_eq!(
                crate::ffi::zone_schema::acacia_zone_registry_register(
                    batch,
                    schema.as_ptr(),
                    schema.len() as u32,
                    Out::from(&mut binding),
                ),
                StatusCode::Ok
            );
        }
        assert_eq!(
            crate::ffi::zone_schema::acacia_zone_registry_commit_registration(batch),
            StatusCode::Ok
        );

        scope.with_mut(|world| {
            let reg = world.resource::<ZoneOverrideRegistry>();
            let rust_binding = acacia_zone::engine::bind_zone_type(&reg, "ffi.test.GainNorm3D").unwrap();
            drop(reg);
            for (priority, weight, gain, tag) in [(10, 0.5_f32, 10.0_f32, 1_i32), (0, 1.0, 2.0, 2)] {
                let block = rust_binding
                    .decode_block(scalar_block_bytes(gain, tag).as_slice())
                    .unwrap();
                let mut authored = ZoneProfile::default();
                insert_zone_override(&mut authored, &rust_binding, block).unwrap();
                let profile = Handle::new(AssetId::new());
                assert!(acacia_loader::engine::handle_set_loading(&profile));
                assert!(acacia_loader::engine::handle_set_loaded(&profile, authored));
                let e = world.spawn();
                world.add_component(
                    e,
                    Zone3D::default()
                        .with_shape(ZoneShape3D::Box {
                            size: Vector3::splat(4.0),
                        })
                        .with_priority(priority)
                        .with_weight(weight)
                        .with_profile_handle(profile),
                );
                world.add_component(e, WorldTransform3D::identity());
            }
        });

        assert_eq!(acacia_zone_prepare(), StatusCode::Ok);
        let mut snap = 0_u64;
        assert_eq!(acacia_zone_snapshot3d_acquire(Out::from(&mut snap)), StatusCode::Ok);
        let mut query = 0_u64;
        assert_eq!(
            acacia_zone_snapshot3d_query(snap, Vec3::ZERO, u32::MAX, Out::from(&mut query)),
            StatusCode::Ok
        );

        // Wrong mask length is rejected explicitly.
        let bad_mask = [1_u8; 1];
        // SAFETY: bad_mask is a valid slice and read_bytes provides a valid output buffer.
        let err = unsafe {
            read_bytes(|out_ptr, cap, req| {
                acacia_zone_query3d_contributions(
                    query,
                    binding,
                    bad_mask.as_ptr(),
                    bad_mask.len() as u32,
                    out_ptr,
                    cap,
                    req,
                )
            })
        };
        assert_eq!(err, Err(StatusCode::InvalidArgument));

        // All eligible -> priority 10 takes 0.5, priority 0 takes remaining 0.5 -> gain 0.5*10 + 0.5*2 = 6.0.
        // SAFETY: read_bytes allocates an exact-sized writable output buffer on retry.
        let packed = unsafe {
            read_bytes(|out_ptr, cap, req| {
                acacia_zone_query3d_contributions(query, binding, std::ptr::null(), 0, out_ptr, cap, req)
            })
        }
        .unwrap();
        let count = u32::from_le_bytes(packed[0..4].try_into().unwrap()) as usize;
        assert_eq!(count, 2);
        let w0 = f64::from_le_bytes(packed[8 + 24..8 + 32].try_into().unwrap());
        let w1 = f64::from_le_bytes(packed[8 + 56 + 24..8 + 56 + 32].try_into().unwrap());
        assert!((w0 - 0.5).abs() < 1e-6);
        assert!((w1 - 0.5).abs() < 1e-6);

        // Exclude priority 10 (second canonical hit in ascending priority order: [priority 0, priority 10]).
        let mask = [1_u8, 0_u8];
        let base = scalar_block_bytes(0.0, 0);
        // SAFETY: base and mask point to valid slices and read_bytes supplies the output buffer.
        let filtered_bytes = unsafe {
            read_bytes(|out_ptr, cap, req| {
                acacia_zone_query3d_resolve(
                    query,
                    binding,
                    base.as_ptr(),
                    base.len() as u32,
                    mask.as_ptr(),
                    mask.len() as u32,
                    out_ptr,
                    cap,
                    req,
                )
            })
        }
        .unwrap();
        let filtered = scope.with_mut(|world| {
            let reg = world.resource::<ZoneOverrideRegistry>();
            let rust_binding = acacia_zone::engine::bind_zone_type(&reg, "ffi.test.GainNorm3D").unwrap();
            rust_binding.decode_block(filtered_bytes.as_slice()).unwrap()
        });
        assert_eq!(filtered.get("gain").unwrap().value, acacia_core::SettingValue::F32(2.0));
        assert_eq!(filtered.get("tag").unwrap().value, acacia_core::SettingValue::I32(2));

        let mut total = 0_u32;
        // SAFETY: a null output with no capacity only asks for the total.
        let status = unsafe { acacia_zone_query3d_hits(query, std::ptr::null_mut(), 0, Out::from(&mut total)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(total, 2);
        let empty = FfiZoneHit {
            source: acacia_scripting_core::ffi::access::ffi_entity(acacia_core::Entity::PLACEHOLDER),
            profile_id: [0; 16],
            factor: 0.0,
            priority: -1,
            is_global: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
        };
        let mut one = [empty];
        // SAFETY: one is writable for its single element.
        let status = unsafe { acacia_zone_query3d_hits(query, one.as_mut_ptr(), 1, Out::from(&mut total)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(total, 2, "a short buffer still learns every hit");
        assert_eq!((one[0].priority, one[0].is_global, one[0].factor), (0, 0, 1.0));
        let mut both = [empty; 2];
        // SAFETY: both is writable for its two elements.
        let status = unsafe { acacia_zone_query3d_hits(query, both.as_mut_ptr(), 2, Out::from(&mut total)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            both.map(|hit| (hit.priority, hit.is_global, hit.factor)),
            [(0, 0, 1.0), (10, 0, 0.5)]
        );
        assert_ne!(both[0].profile_id, both[1].profile_id);
        // SAFETY: a null total is refused before anything is written.
        let status = unsafe { acacia_zone_query3d_hits(query, both.as_mut_ptr(), 2, Out::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(size_of::<FfiZoneHit>(), 40);

        assert_eq!(acacia_zone_query3d_release(query), StatusCode::Ok);
        assert_eq!(acacia_zone_snapshot3d_release(snap), StatusCode::Ok);
    })
    .expect("world bound");
}
