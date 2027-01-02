use acacia_core::{AssetId, Color, SettingValue, SettingValueKind, Vector2, Vector3, Vector4};
use acacia_ecs::World;
use acacia_ffi_abi::{Out, out_value};
use acacia_render::CameraRenderOverrides;
use acacia_render::engine::{
    setting_value_from_binary_value, setting_value_kind_from_u8, setting_value_to_binary_value,
};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    DeferredCommandScope, begin_script_overlay, end_script_overlay, flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::*;

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<CameraRenderOverrides>("CameraRenderOverrides");
    world
}

/// A camera's entity carrying default overrides, as a loaded node asset leaves it.
fn authored(world: &mut World) -> acacia_core::Entity {
    let entity = world.spawn();
    world.add_component(entity, CameraRenderOverrides::default());
    entity
}

fn read_setting(entity: FfiEntity, feature: &str, key: &str) -> Result<Option<SettingValue>, StatusCode> {
    let mut has_value = 0_u8;
    let mut kind = 0_u8;
    let mut required = 0_u32;
    // SAFETY: byte slices are valid for the call; null output buffer queries required size.
    let status = unsafe {
        acacia_camera_render_overrides_get_feature_setting(
            entity,
            feature.as_ptr(),
            feature.len() as i32,
            key.as_ptr(),
            key.len() as i32,
            Out::from(&mut has_value),
            Out::from(&mut kind),
            std::ptr::null_mut(),
            0,
            Out::from(&mut required),
        )
    };
    if status == StatusCode::Ok && has_value == 0 {
        return Ok(None);
    }
    if required == 0 {
        return Err(status);
    }
    let mut buf = vec![0_u8; required as usize];
    // SAFETY: `buf` has `required` writable bytes.
    let status = unsafe {
        acacia_camera_render_overrides_get_feature_setting(
            entity,
            feature.as_ptr(),
            feature.len() as i32,
            key.as_ptr(),
            key.len() as i32,
            Out::from(&mut has_value),
            Out::from(&mut kind),
            buf.as_mut_ptr(),
            required,
            Out::from(&mut required),
        )
    };
    if status != StatusCode::Ok {
        return Err(status);
    }
    let kind = setting_value_kind_from_u8(kind).expect("valid kind byte");
    let decoded = acacia_binary::binary_value::decode(&buf).expect("valid binary payload");
    Ok(Some(
        setting_value_from_binary_value(kind, &decoded).expect("valid SettingValue"),
    ))
}

fn write_setting(entity: FfiEntity, feature: &str, key: &str, value: &SettingValue) -> StatusCode {
    let wire = setting_value_to_binary_value(value).unwrap();
    let bytes = acacia_binary::binary_value::encode(&wire).unwrap();
    // SAFETY: byte slices are valid for the call.
    unsafe {
        acacia_camera_render_overrides_set_feature_setting(
            entity,
            feature.as_ptr(),
            feature.len() as i32,
            key.as_ptr(),
            key.len() as i32,
            acacia_render::engine::setting_value_kind_to_u8(value.kind()),
            bytes.as_ptr(),
            bytes.len() as i32,
        )
    }
}

#[test]
fn mutate_read_and_clear_round_trip() {
    let mut world = setup_world();
    let entity = FfiEntity::from(authored(&mut world));
    enter_world(&mut world, |_| {
        let (status, empty) = out_value(|out| acacia_camera_render_overrides_is_empty(entity, out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(empty, 1);

        let feature = "acacia::bloom";
        // SAFETY: `feature` bytes are valid UTF-8.
        let status = unsafe {
            acacia_camera_render_overrides_set_feature_enabled(entity, feature.as_ptr(), feature.len() as i32, 0)
        };
        assert_eq!(status, StatusCode::Ok);

        let mut has_value = 0_u8;
        let mut enabled = 1_u8;
        // SAFETY: `feature` bytes and out pointers are valid.
        let status = unsafe {
            acacia_camera_render_overrides_get_feature_enabled(
                entity,
                feature.as_ptr(),
                feature.len() as i32,
                Out::from(&mut has_value),
                Out::from(&mut enabled),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((has_value, enabled), (1, 0));

        let values = [
            ("b", SettingValue::Bool(true)),
            ("i", SettingValue::Int(-5)),
            ("u", SettingValue::UInt(8)),
            ("f", SettingValue::Float(1.5)),
            ("v2", SettingValue::Vector2(Vector2::new(1.0, 2.0))),
            ("v3", SettingValue::Vector3(Vector3::new(1.0, 2.0, 3.0))),
            ("v4", SettingValue::Vector4(Vector4::new(1.0, 2.0, 3.0, 4.0))),
            ("c", SettingValue::Color(Color::new(0.2, 0.4, 0.6, 0.8))),
            ("e", SettingValue::Enum(1)),
            ("a", SettingValue::AssetReference(AssetId::from_stable_name("ffi-test"))),
            ("n", SettingValue::NameReference("profile".to_owned())),
        ];
        for (key, value) in &values {
            assert_eq!(write_setting(entity, feature, key, value), StatusCode::Ok);
            assert_eq!(read_setting(entity, feature, key), Ok(Some(value.clone())));
        }

        let mut removed = 0_u8;
        // SAFETY: valid pointers.
        let status = unsafe {
            acacia_camera_render_overrides_clear_feature_setting(
                entity,
                feature.as_ptr(),
                feature.len() as i32,
                b"f".as_ptr(),
                1,
                Out::from(&mut removed),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(removed, 1);
        assert_eq!(read_setting(entity, feature, "f"), Ok(None));

        assert_eq!(acacia_camera_render_overrides_clear_all(entity), StatusCode::Ok);
        let (status, empty) = out_value(|out| acacia_camera_render_overrides_is_empty(entity, out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(empty, 1);
    })
    .expect("world entered");
}

#[test]
fn every_export_requires_authored_overrides() {
    let mut world = setup_world();
    let bare = world.spawn();
    let entity = FfiEntity::from(bare);
    enter_world(&mut world, |scope| {
        let feature = "acacia::bloom";
        let (status, _) = out_value(|out| acacia_camera_render_overrides_is_empty(entity, out));
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(
            acacia_scripting_core::error_buffer::peek_last_error(),
            "entity has no CameraRenderOverrides"
        );
        // SAFETY: `feature` bytes are valid UTF-8.
        let status = unsafe {
            acacia_camera_render_overrides_set_feature_enabled(entity, feature.as_ptr(), feature.len() as i32, 1)
        };
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(
            write_setting(entity, feature, "threshold", &SettingValue::Float(1.0)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            read_setting(entity, feature, "threshold"),
            Err(StatusCode::ComponentNotFound)
        );
        assert_eq!(
            acacia_camera_render_overrides_clear_all(entity),
            StatusCode::ComponentNotFound
        );
        scope.with_mut(|world| {
            assert!(
                world.get_component::<CameraRenderOverrides>(bare).is_none(),
                "a refused write attaches nothing"
            );
        });
    })
    .expect("world entered");
}

#[test]
fn deferred_commands_read_through_overlay_and_commit_on_flush() {
    let mut world = setup_world();
    let entity = authored(&mut world);
    let ffi_entity = FfiEntity::from(entity);
    enter_world(&mut world, |scope| {
        acacia_scripting_core::ffi::world_ptr::with_world(|world| {
            let deferred = DeferredCommandScope::enter_without_write_access(world);
            begin_script_overlay();
            let feature = "acacia::depth_of_field";
            // SAFETY: valid UTF-8 span.
            let status = unsafe {
                acacia_camera_render_overrides_set_feature_enabled(
                    ffi_entity,
                    feature.as_ptr(),
                    feature.len() as i32,
                    1,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(
                write_setting(ffi_entity, feature, "max_blur_radius", &SettingValue::Float(0.05)),
                StatusCode::Ok
            );
            assert_eq!(
                read_setting(ffi_entity, feature, "max_blur_radius"),
                Ok(Some(SettingValue::Float(0.05)))
            );
            deferred.commit();
            end_script_overlay();
        })
        .unwrap();
        scope.with_mut(|world| {
            assert!(
                world
                    .get_component::<CameraRenderOverrides>(entity)
                    .expect("authored overrides")
                    .is_empty(),
                "a deferred write waits for the flush"
            );
            flush_core_commands(world);
            let stored = world
                .get_component::<CameraRenderOverrides>(entity)
                .expect("committed on flush");
            assert_eq!(stored.feature_enabled("acacia::depth_of_field"), Some(true));
            assert_eq!(
                stored.feature_setting("acacia::depth_of_field", "max_blur_radius"),
                Some(&SettingValue::Float(0.05))
            );
        });
    })
    .expect("world entered");
}

#[test]
fn a_deferred_write_does_not_restore_overrides_removed_before_the_flush() {
    let mut world = setup_world();
    let entity = authored(&mut world);
    let ffi_entity = FfiEntity::from(entity);
    enter_world(&mut world, |scope| {
        acacia_scripting_core::ffi::world_ptr::with_world(|world| {
            let deferred = DeferredCommandScope::enter_without_write_access(world);
            begin_script_overlay();
            let feature = "acacia::bloom";
            // SAFETY: valid UTF-8 span.
            let status = unsafe {
                acacia_camera_render_overrides_set_feature_enabled(
                    ffi_entity,
                    feature.as_ptr(),
                    feature.len() as i32,
                    1,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            deferred.commit();
            end_script_overlay();
        })
        .unwrap();
        scope.with_mut(|world| {
            world.remove_component::<CameraRenderOverrides>(entity);
            flush_core_commands(world);
            assert!(world.get_component::<CameraRenderOverrides>(entity).is_none());
        });
    })
    .expect("world entered");
}

#[test]
fn invalid_arguments_are_rejected_without_mutating() {
    let mut world = setup_world();
    let entity = FfiEntity::from(authored(&mut world));
    enter_world(&mut world, |_| {
        // SAFETY: testing invalid arguments rejected at the boundary.
        let bad_enabled = unsafe {
            acacia_camera_render_overrides_set_feature_enabled(
                entity,
                b"acacia::bloom".as_ptr(),
                "acacia::bloom".len() as i32,
                2,
            )
        };
        assert_eq!(bad_enabled, StatusCode::InvalidArgument);

        // SAFETY: empty feature ID rejected.
        let empty_id = unsafe { acacia_camera_render_overrides_set_feature_enabled(entity, b" ".as_ptr(), 1, 1) };
        assert_eq!(empty_id, StatusCode::InvalidArgument);

        let bytes = acacia_binary::binary_value::encode(&acacia_binary::Value::Float(f64::NAN)).unwrap();
        // SAFETY: non-finite F32 rejected.
        let bad_float = unsafe {
            acacia_camera_render_overrides_set_feature_setting(
                entity,
                b"acacia::bloom".as_ptr(),
                "acacia::bloom".len() as i32,
                b"intensity".as_ptr(),
                "intensity".len() as i32,
                acacia_render::engine::setting_value_kind_to_u8(SettingValueKind::Float),
                bytes.as_ptr(),
                bytes.len() as i32,
            )
        };
        assert_eq!(bad_float, StatusCode::InvalidArgument);

        assert_eq!(
            acacia_camera_render_overrides_is_empty(entity, Out::null()),
            StatusCode::InvalidArgument
        );
    })
    .expect("world entered");
}
