use acacia_binary::Value;
use acacia_core::{AssetId, SettingBlock, SettingSchema};
use acacia_ecs::World;
use acacia_render::config::settings::{f32_field, setting_f32};
use acacia_render::config::{
    FeatureSettingError, RenderFeatureConstructorRegistry, RenderFeatureDescriptor, apply_authored_config,
};
use acacia_render::{AcaciaRenderFeature, AcaciaRenderer, CameraSourceKind, RenderPassEvent};
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;

struct NamedFeature {
    id: &'static str,
    name: &'static str,
    event: RenderPassEvent,
    gain: f32,
}

impl NamedFeature {
    fn schema(id: &str) -> SettingSchema {
        SettingSchema {
            type_name: id.to_owned(),
            fields: vec![f32_field("gain", 1.0, Some(0.0), Some(4.0))],
        }
    }
}

impl AcaciaRenderFeature for NamedFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        self.name
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(self.event)
    }

    fn add_passes(&self, _graph: &mut acacia_render::RenderGraph, _ctx: &acacia_render::RenderGraphContext<'_>) {}
}

impl acacia_render::engine::NativeRenderFeature for NamedFeature {
    fn settings_schema(&self) -> SettingSchema {
        Self::schema(self.id)
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        self.gain = setting_f32(settings, "gain")?;
        Ok(())
    }
}

fn assembled_world() -> World {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    let mut registry = RenderFeatureConstructorRegistry::new();
    registry.register(
        RenderFeatureDescriptor::new("test::feature", "TestFeatureAsset")
            .with_settings(NamedFeature::schema("test::feature"))
            .with_event(RenderPassEvent::Opaques),
        |_| {
            Ok(Box::new(NamedFeature {
                id: "test::feature",
                name: "Test Feature",
                event: RenderPassEvent::Opaques,
                gain: 1.0,
            }))
        },
    );
    registry.register(
        RenderFeatureDescriptor::new("test::extra", "ExtraFeatureAsset")
            .with_settings(NamedFeature::schema("test::extra"))
            .with_event(RenderPassEvent::PostProcessing),
        |_| {
            Ok(Box::new(NamedFeature {
                id: "test::extra",
                name: "Extra Feature",
                event: RenderPassEvent::PostProcessing,
                gain: 1.0,
            }))
        },
    );
    registry.register_renderer_settings(
        CameraSourceKind::Camera3D,
        SettingSchema {
            type_name: "acacia.render.renderer3d".to_owned(),
            fields: vec![f32_field("exposure_bias", 0.0, Some(-8.0), Some(8.0))],
        },
    );
    world.insert_resource(registry);
    let value: Value =
        toml::from_str("type = \"acacia.render.renderer3d\"\n[[features]]\nid = \"test::feature\"\nenabled = true\n")
            .unwrap();
    let bytes = acacia_binary::binary_value::encode(&value).unwrap();
    apply_authored_config(&mut world, &bytes).unwrap();
    world
}

#[test]
fn renderer_feature_exports_round_trip_and_validate() {
    let mut world = assembled_world();
    let nil = acacia_core::engine::asset_id_as_bytes(&AssetId::NIL);

    enter_world(&mut world, |_| {
        // SAFETY: all pointers reference valid stack/static buffers for the duration of each call.
        unsafe {
            assert_eq!(acacia_renderer_get_feature_count(0, std::ptr::null()), 1);
            assert_eq!(acacia_renderer_get_feature_count(0, nil.as_ptr()), 1);
            assert_eq!(acacia_renderer_get_feature_count(1, std::ptr::null()), 0);
            assert_eq!(acacia_renderer_get_feature_enabled(0, std::ptr::null(), 0), 1);

            let mut buf = [0_u8; 32];
            let len = acacia_renderer_get_feature_id(0, std::ptr::null(), 0, buf.as_mut_ptr(), 32);
            assert_eq!(len, "test::feature".len() as i32);
            assert_eq!(&buf[..len as usize], b"test::feature");

            let name_len = acacia_renderer_get_feature_name(0, std::ptr::null(), 0, buf.as_mut_ptr(), 32);
            assert_eq!(name_len, "Test Feature".len() as i32);
            assert_eq!(&buf[..name_len as usize], b"Test Feature");

            // Out-of-range and negative indices return 0.
            assert_eq!(
                acacia_renderer_get_feature_id(0, std::ptr::null(), 1, buf.as_mut_ptr(), 32),
                0
            );
            assert_eq!(
                acacia_renderer_get_feature_id(0, std::ptr::null(), -1, buf.as_mut_ptr(), 32),
                0
            );

            // Toggle enabled.
            let id = b"test::feature";
            assert_eq!(
                acacia_renderer_set_feature_enabled(0, std::ptr::null(), id.as_ptr(), id.len() as i32, 0),
                StatusCode::Ok
            );
            assert_eq!(acacia_renderer_get_feature_enabled(0, std::ptr::null(), 0), 0);

            // Update setting.
            let key = b"gain";
            let encoded_val = acacia_binary::binary_value::encode(&Value::Float(2.5)).unwrap();
            assert_eq!(
                acacia_renderer_set_feature_setting(
                    0,
                    std::ptr::null(),
                    id.as_ptr(),
                    id.len() as i32,
                    key.as_ptr(),
                    key.len() as i32,
                    encoded_val.as_ptr(),
                    encoded_val.len() as i32,
                ),
                StatusCode::Ok
            );

            // Insert, move, and remove extra feature.
            let extra = b"test::extra";
            assert_eq!(
                acacia_renderer_insert_feature(
                    0,
                    std::ptr::null(),
                    extra.as_ptr(),
                    extra.len() as i32,
                    1,
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    std::ptr::null(),
                    0,
                ),
                StatusCode::Ok
            );
            assert_eq!(acacia_renderer_get_feature_count(0, std::ptr::null()), 2);

            let before = b"BeforeRendering";
            assert_eq!(
                acacia_renderer_move_feature(
                    0,
                    std::ptr::null(),
                    extra.as_ptr(),
                    extra.len() as i32,
                    before.as_ptr(),
                    before.len() as i32,
                    0,
                ),
                StatusCode::Ok
            );
            let first_len = acacia_renderer_get_feature_id(0, std::ptr::null(), 0, buf.as_mut_ptr(), 32);
            assert_eq!(&buf[..first_len as usize], b"test::extra");

            assert_eq!(
                acacia_renderer_remove_feature(0, std::ptr::null(), extra.as_ptr(), extra.len() as i32),
                StatusCode::Ok
            );
            assert_eq!(acacia_renderer_get_feature_count(0, std::ptr::null()), 1);
        }
    })
    .expect("no world is bound");
}

#[test]
fn get_setting_info_encodes_feature_and_renderer_schemas() {
    let mut world = assembled_world();

    enter_world(&mut world, |_| {
        let id = b"test::feature";
        let mut required = 0_u32;
        // SAFETY: all input/output buffers and length slots are valid for the duration of each call.
        unsafe {
            let status = acacia_renderer_get_setting_info(
                0,
                std::ptr::null(),
                id.as_ptr(),
                id.len() as i32,
                std::ptr::null_mut(),
                0,
                Out::from(&mut required),
            );
            assert_eq!(status, StatusCode::InvalidArgument);
            assert!(required > 0);

            let mut bytes = vec![0_u8; required as usize];
            let status = acacia_renderer_get_setting_info(
                0,
                std::ptr::null(),
                id.as_ptr(),
                id.len() as i32,
                bytes.as_mut_ptr(),
                required,
                Out::from(&mut required),
            );
            assert_eq!(status, StatusCode::Ok);
            let value = acacia_binary::binary_value::decode(&bytes).unwrap();
            let schema: SettingSchema = acacia_binary::from_value(value).unwrap();
            assert_eq!(schema.type_name, "test::feature");
            assert_eq!(schema.fields.len(), 1);
            assert_eq!(schema.fields[0].name, "gain");

            // Renderer settings schema with empty id.
            let mut r_required = 0_u32;
            let _ = acacia_renderer_get_setting_info(
                0,
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                Out::from(&mut r_required),
            );
            let mut r_bytes = vec![0_u8; r_required as usize];
            let status = acacia_renderer_get_setting_info(
                0,
                std::ptr::null(),
                std::ptr::null(),
                0,
                r_bytes.as_mut_ptr(),
                r_required,
                Out::from(&mut r_required),
            );
            assert_eq!(status, StatusCode::Ok);
            let r_value = acacia_binary::binary_value::decode(&r_bytes).unwrap();
            let r_schema: SettingSchema = acacia_binary::from_value(r_value).unwrap();
            assert_eq!(r_schema.type_name, "acacia.render.renderer3d");
        }
    })
    .expect("no world is bound");
}
