use std::collections::BTreeMap;
use std::thread;

use acacia_binary::{Table, Value};
use acacia_core::{AssetId, Color};
use acacia_core::{SettingBlend, SettingEnumValue, SettingField, SettingSchema, SettingValue, SettingValueKind};
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_loader::AssetServer;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_zone::__private::SchemaBody;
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
fn zone_schema_ffi_registry_profile_publish_and_reload() {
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

        let mut profile = 0u64;
        assert_eq!(
            profiles::acacia_zone_profile_create(Out::from(&mut profile)),
            StatusCode::Ok
        );
        let payload = block_bytes(Color::new(0.2, 0.4, 0.6, 1.0), 2);
        assert_eq!(
            // SAFETY: `payload` is valid for `payload.len()` bytes for this call.
            unsafe { profiles::acacia_zone_profile_insert(profile, binding, payload.as_ptr(), payload.len() as u32,) },
            StatusCode::Ok
        );

        let mut present = 0u8;
        let fetched = read_bytes(|ptr, cap, req| {
            // SAFETY: `read_bytes` provides `ptr` writable for `cap` bytes alongside valid `Out` spans.
            unsafe { profiles::acacia_zone_profile_get(profile, binding, ptr, cap, req, Out::from(&mut present)) }
        })
        .unwrap();
        assert_eq!(present, 1);
        assert!(!fetched.is_empty());

        let mut published_bytes = [0u8; 16];
        let nil_bytes = [0u8; 16];
        assert_eq!(
            profiles::acacia_zone_profile_publish(profile, Some(&nil_bytes), Out::from(&mut published_bytes)),
            StatusCode::Ok
        );
        let published_id = AssetId::from_uuid(uuid::Uuid::from_bytes(published_bytes));
        assert_ne!(published_id, AssetId::NIL);

        let mut loaded_bytes = [0u8; 16];
        assert_eq!(
            profiles::acacia_zone_profile_load(Some(&published_bytes), Out::from(&mut loaded_bytes)),
            StatusCode::Ok
        );
        assert_eq!(loaded_bytes, published_bytes);

        let mut cloned = 0u64;
        assert_eq!(
            profiles::acacia_zone_profile_clone(profile, Out::from(&mut cloned)),
            StatusCode::Ok
        );
        let mut removed = 0u8;
        assert_eq!(
            profiles::acacia_zone_profile_remove(cloned, binding, Out::from(&mut removed)),
            StatusCode::Ok
        );
        assert_eq!(removed, 1);

        #[cfg(not(feature = "authoring"))]
        {
            assert_eq!(
                read_bytes(|ptr, cap, req| {
                    // SAFETY: `read_bytes` supplies a writable buffer of `cap` bytes and valid `req` out-pointer.
                    unsafe { profiles::acacia_zone_profile_encode(profile, ptr, cap, req) }
                })
                .unwrap_err(),
                StatusCode::NotReady
            );
            assert!(peek_last_error().contains("UnavailableContent"));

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
                acacia_zone::engine::decode_zone_profile(&unknown_doc, &ZoneOverrideRegistry::new_runtime())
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

        assert_eq!(profiles::acacia_zone_profile_release(cloned), StatusCode::Ok);
        assert_eq!(profiles::acacia_zone_profile_release(profile), StatusCode::Ok);
        assert_eq!(acacia_zone_type_release(binding), StatusCode::Ok);
        assert_eq!(acacia_zone_type_release(next_binding), StatusCode::Ok);
    })
    .unwrap();
}

#[test]
fn zone_registry_and_profile_lock_ordering_holds_under_concurrency() {
    let registry = ZoneOverrideRegistry::new_runtime();
    let schema = custom_schema("ffi.zone.Concurrent");
    let binding = {
        let batch = registry.begin_registration("concurrent-tests").unwrap();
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
    let profile = ZoneProfile::new().with(&binding, block).unwrap();

    thread::scope(|scope| {
        for i in 0..4 {
            let reg = registry.clone();
            let sch = schema.clone();
            let mut prof = profile.clone();
            scope.spawn(move || {
                for step in 0..25 {
                    let b = reg.bind(&sch.type_name).unwrap();
                    let _ = prof.clone();
                    let _ = prof.get(&b);
                    if (i + step) % 3 == 0 {
                        let _ = prof.remove(&b);
                    }
                    match SettingBlock::try_from(&b) {
                        Ok(mut blk) => {
                            blk.set("mode", acacia_core::SettingOverride::set(SettingValue::Enum(1)))
                                .unwrap();
                            if let Err(err) = prof.insert(&b, blk) {
                                assert_eq!(err.code, ZoneErrorCode::StaleBinding);
                            }
                        }
                        Err(err) => assert_eq!(err.code, ZoneErrorCode::StaleBinding),
                    }
                }
            });
        }
        for _ in 0..20 {
            let batch = registry.begin_registration("concurrent-tests").unwrap();
            let _ = batch.register_schema(schema.clone(), ZoneResolveMode::Ordered).unwrap();
            if let Err(err) = batch.commit() {
                assert_ne!(err.code, ZoneErrorCode::WrongThread);
            }
        }
    });
}
