use std::collections::BTreeMap;
use std::thread;

use acacia_binary::{Table, Value};
use acacia_core::{AssetId, Color};
use acacia_core::{SettingBlend, SettingEnumValue, SettingField, SettingSchema, SettingValue, SettingValueKind};
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_loader::AssetServer;
use acacia_loader::handle::UntypedHandle;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::alloc_asset_handle;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::write_world;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_zone::__private::SchemaBody;
use acacia_zone::engine::{encode_zone_profile, insert_zone_override, remove_zone_override};
use acacia_zone::{ZoneErrorCode, ZoneOverrideRegistry, ZoneProfile, ZoneResolveMode};

use super::*;

fn zone_schema_bytes(schema: &SettingSchema) -> Vec<u8> {
    let value = acacia_binary::to_value(SchemaBody::new(schema, ZoneResolveMode::Ordered)).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
}

fn custom_schema(type_name: &str) -> SettingSchema {
    SettingSchema::new(
        type_name.into(),
        vec![
            SettingField::new(
                "tint".into(),
                SettingValueKind::Color,
                SettingValue::Color(Color::WHITE),
                SettingBlend::Lerp,
                "Tint".into(),
                String::new(),
                None,
                Vec::new(),
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
            SettingField::new(
                "mode".into(),
                SettingValueKind::Enum,
                SettingValue::Enum(1),
                SettingBlend::Step,
                "Mode".into(),
                String::new(),
                None,
                vec![SettingEnumValue::new("One", 1), SettingEnumValue::new("Two", 2)],
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
        ],
    )
    .unwrap()
}

fn block_bytes(tint: Color, mode: i32) -> Vec<u8> {
    let fields = Value::Array(vec![
        Value::Table(Table::from([
            ("name".into(), Value::String("tint".into())),
            ("overrides".into(), Value::Boolean(true)),
            ("value".into(), acacia_binary::to_value(tint).unwrap()),
        ])),
        Value::Table(Table::from([
            ("name".into(), Value::String("mode".into())),
            ("overrides".into(), Value::Boolean(true)),
            ("value".into(), Value::Integer(i64::from(mode))),
        ])),
    ]);
    acacia_binary::binary_value::encode(&fields).unwrap()
}

fn read_bytes(mut call: impl FnMut(*mut u8, u32, Out<'_, u32>) -> StatusCode) -> Result<Vec<u8>, StatusCode> {
    let mut required = 0u32;
    let first = call(std::ptr::null_mut(), 0, Out::from(&mut required));
    if first != StatusCode::Ok && !(first == StatusCode::InvalidArgument && required > 0) {
        return Err(first);
    }
    let mut buf = vec![0u8; required as usize];
    let second = call(buf.as_mut_ptr(), required, Out::from(&mut required));
    if second != StatusCode::Ok {
        return Err(second);
    }
    Ok(buf)
}

#[test]
fn zone_schema_ffi_registry_reads_loaded_profiles_and_reloads() {
    let mut world = World::new();
    world.insert_resource(AssetServer::new());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_zone_install(), StatusCode::Ok);

        let owner = b"ffi-zone-tests";
        let mut batch = 0u64;
        assert_eq!(
            // SAFETY: `owner` is valid for `owner.len()` bytes and `batch` is writable.
            unsafe {
                acacia_zone_registry_begin_registration(owner.as_ptr(), owner.len() as u32, Out::from(&mut batch))
            },
            StatusCode::Ok
        );
        let schema_bytes = zone_schema_bytes(&custom_schema("ffi.zone.CustomLook"));
        let mut binding = 0u64;
        assert_eq!(
            // SAFETY: `schema_bytes` is valid for `schema_bytes.len()` bytes and `binding` is writable.
            unsafe {
                acacia_zone_registry_register(
                    batch,
                    schema_bytes.as_ptr(),
                    schema_bytes.len() as u32,
                    Out::from(&mut binding),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(acacia_zone_registry_commit_registration(batch), StatusCode::Ok);

        let payload = block_bytes(Color::new(0.2, 0.4, 0.6, 1.0), 2);
        let (asset_id, asset) = write_world(|world| {
            let binding =
                acacia_zone::engine::bind_zone_type(&world.resource::<ZoneOverrideRegistry>(), "ffi.zone.CustomLook")
                    .unwrap();
            let mut authored = ZoneProfile::default();
            insert_zone_override(&mut authored, &binding, binding.decode_block(&payload).unwrap()).unwrap();
            let id = AssetId::new();
            let handle = world
                .resource::<AssetServer>()
                .load_from_bytes::<ZoneProfile>(id, &encode_zone_profile(&authored).unwrap());
            (id, alloc_asset_handle(UntypedHandle::from_typed(&handle)))
        })
        .unwrap();

        let mut profile = 0u64;
        assert_eq!(
            profiles::acacia_zone_profile_clone(asset, Out::from(&mut profile)),
            StatusCode::Ok
        );
        let mut present = 0u8;
        let fetched = read_bytes(|ptr, cap, req| {
            // SAFETY: `read_bytes` provides `ptr` writable for `cap` bytes alongside valid `Out` spans.
            unsafe { profiles::acacia_zone_profile_get(profile, binding, ptr, cap, req, Out::from(&mut present)) }
        })
        .unwrap();
        assert_eq!(present, 1);
        assert_eq!(fetched, payload);
        assert_eq!(profiles::acacia_zone_profile_validate(profile), StatusCode::Ok);

        let asset_bytes = *asset_id.value().as_bytes();
        let mut loaded_bytes = [0u8; 16];
        assert_eq!(
            profiles::acacia_zone_profile_load(Some(&asset_bytes), Out::from(&mut loaded_bytes)),
            StatusCode::Ok
        );
        assert_eq!(loaded_bytes, asset_bytes);

        let mut from_profile = 0u64;
        assert_ne!(
            profiles::acacia_zone_profile_clone(profile, Out::from(&mut from_profile)),
            StatusCode::Ok
        );
        assert!(peek_last_error().contains("StaleHandle"));

        #[cfg(not(feature = "authoring"))]
        {
            let unknown_doc =
                acacia_binary::binary_value::encode(&acacia_binary::Value::Table(acacia_binary::Table::from([
                    (
                        "type".into(),
                        acacia_binary::Value::String("acacia.zone.zoneprofile".into()),
                    ),
                    (
                        "overrides".into(),
                        acacia_binary::Value::Array(vec![acacia_binary::Value::Table(acacia_binary::Table::from([
                            (
                                "type_name".into(),
                                acacia_binary::Value::String("future.UnknownOverride".into()),
                            ),
                            ("fields".into(), acacia_binary::Value::Array(Vec::new())),
                        ]))]),
                    ),
                ])))
                .unwrap();
            assert_eq!(
                acacia_zone::engine::decode_zone_profile(&unknown_doc, &acacia_zone::engine::runtime_zone_registry())
                    .unwrap_err()
                    .code,
                ZoneErrorCode::UnavailableContent
            );
        }

        let mut rebatch = 0u64;
        assert_eq!(
            // SAFETY: `owner` is valid for `owner.len()` bytes and `rebatch` is writable.
            unsafe {
                acacia_zone_registry_begin_registration(owner.as_ptr(), owner.len() as u32, Out::from(&mut rebatch))
            },
            StatusCode::Ok
        );
        let mut next_binding = 0u64;
        assert_eq!(
            // SAFETY: `schema_bytes` is valid for `schema_bytes.len()` bytes and `next_binding` is writable.
            unsafe {
                acacia_zone_registry_register(
                    rebatch,
                    schema_bytes.as_ptr(),
                    schema_bytes.len() as u32,
                    Out::from(&mut next_binding),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(acacia_zone_registry_commit_registration(rebatch), StatusCode::Ok);

        assert_eq!(
            read_bytes(|ptr, cap, req| {
                // SAFETY: `read_bytes` supplies a writable buffer of `cap` bytes and valid `req` out-pointer.
                unsafe { acacia_zone_type_schema(binding, ptr, cap, req) }
            })
            .unwrap_err(),
            StatusCode::InvalidHandle
        );
        assert!(peek_last_error().contains("StaleBinding"));
        assert!(
            read_bytes(|ptr, cap, req| {
                // SAFETY: `read_bytes` supplies a writable buffer of `cap` bytes and valid `req` out-pointer.
                unsafe { acacia_zone_type_schema(next_binding, ptr, cap, req) }
            })
            .is_ok()
        );

        assert_eq!(profiles::acacia_zone_profile_release(profile), StatusCode::Ok);
        assert_eq!(acacia_zone_type_release(binding), StatusCode::Ok);
        assert_eq!(acacia_zone_type_release(next_binding), StatusCode::Ok);
    })
    .unwrap();
}

#[test]
fn a_zone_call_that_panics_keeps_the_handles_already_given_out() {
    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_zone_install(), StatusCode::Ok);
        let owner = b"ffi-zone-panic-tests";
        let mut batch = 0u64;
        assert_eq!(
            // SAFETY: `owner` is valid for `owner.len()` bytes and `batch` is writable.
            unsafe {
                acacia_zone_registry_begin_registration(owner.as_ptr(), owner.len() as u32, Out::from(&mut batch))
            },
            StatusCode::Ok
        );

        assert_eq!(
            acacia_ffi_abi::guard(|| run(|_, _| panic!("a zone call panics"))),
            StatusCode::InternalError
        );

        assert_eq!(acacia_zone_registry_commit_registration(batch), StatusCode::Ok);
    })
    .unwrap();
}

#[test]
fn zone_registry_and_profile_lock_ordering_holds_under_concurrency() {
    let registry = acacia_zone::engine::runtime_zone_registry();
    let schema = custom_schema("ffi.zone.Concurrent");
    let binding = {
        let batch = acacia_zone::engine::begin_zone_registration(&registry, "concurrent-tests").unwrap();
        let b = batch.register_schema(schema.clone(), ZoneResolveMode::Ordered).unwrap();
        batch.commit().unwrap();
        b
    };

    let mut block = SettingBlock::try_from(&binding).unwrap();
    let fields = BTreeMap::from([(
        "mode".to_owned(),
        acacia_core::SettingOverride::set(SettingValue::Enum(2)),
    )]);
    for (name, val) in fields {
        block.set(&name, val).unwrap();
    }
    let mut profile = ZoneProfile::default();
    insert_zone_override(&mut profile, &binding, block).unwrap();

    thread::scope(|scope| {
        for i in 0..4 {
            let reg = registry.clone();
            let sch = schema.clone();
            let mut prof = profile.clone();
            scope.spawn(move || {
                for step in 0..25 {
                    let b = acacia_zone::engine::bind_zone_type(&reg, &sch.type_name).unwrap();
                    let _ = prof.clone();
                    let _ = prof.get(&b);
                    if (i + step) % 3 == 0 {
                        let _ = remove_zone_override(&mut prof, &b);
                    }
                    match SettingBlock::try_from(&b) {
                        Ok(mut blk) => {
                            blk.set("mode", acacia_core::SettingOverride::set(SettingValue::Enum(1)))
                                .unwrap();
                            if let Err(err) = insert_zone_override(&mut prof, &b, blk) {
                                assert_eq!(err.code, ZoneErrorCode::StaleBinding);
                            }
                        }
                        Err(err) => assert_eq!(err.code, ZoneErrorCode::StaleBinding),
                    }
                }
            });
        }
        for _ in 0..20 {
            let batch = acacia_zone::engine::begin_zone_registration(&registry, "concurrent-tests").unwrap();
            let _ = batch.register_schema(schema.clone(), ZoneResolveMode::Ordered).unwrap();
            if let Err(err) = batch.commit() {
                assert_ne!(err.code, ZoneErrorCode::WrongThread);
            }
        }
    });
}
