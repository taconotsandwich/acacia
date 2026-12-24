use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_core::{AssetId, Color, SettingBlock, SettingSchema, SettingValue};
use acacia_ecs::World;
use acacia_node::NodeComponentRegistry;
use glam::{Vec2, Vec3, Vec4};

use super::*;
use crate::config::settings::{f32_field, setting_f32};
use crate::config::{FeatureSettingError, RenderFeatureConstructorRegistry, RenderFeatureDescriptor};
use crate::driver::RenderOutputDescriptor;
use crate::{AcaciaRenderFeature, AcaciaRenderer, RenderGraph, RenderGraphContext, RenderPassEvent};

#[test]
fn overrides_api_round_trips_enabled_and_settings_and_clears_cleanly() {
    let mut overrides = CameraRenderOverrides::default();
    assert!(overrides.is_empty());
    assert_eq!(overrides.feature_enabled("acacia::bloom"), None);
    assert_eq!(overrides.feature_setting("acacia::bloom", "intensity"), None);

    overrides.set_feature_enabled("acacia::bloom", false);
    assert!(!overrides.is_empty());
    assert_eq!(overrides.feature_enabled("acacia::bloom"), Some(false));

    overrides.set_feature_setting("acacia::bloom", "intensity", SettingValue::F32(1.75));
    assert_eq!(
        overrides.feature_setting("acacia::bloom", "intensity"),
        Some(&SettingValue::F32(1.75))
    );

    assert!(overrides.clear_feature_enabled("acacia::bloom"));
    assert!(!overrides.clear_feature_enabled("acacia::bloom"));
    assert_eq!(overrides.feature_enabled("acacia::bloom"), None);
    assert!(!overrides.is_empty());

    assert!(overrides.clear_feature_setting("acacia::bloom", "intensity"));
    assert!(!overrides.clear_feature_setting("acacia::bloom", "intensity"));
    assert!(overrides.is_empty());

    overrides.set_feature_enabled("acacia::depth_of_field", true);
    overrides.set_feature_setting("acacia::tonemap", "contrast", SettingValue::F32(1.2));
    overrides.clear_all();
    assert!(overrides.is_empty());
}

#[test]
fn node_component_and_serde_round_trip_all_setting_value_kinds() {
    let mut world = World::new();
    world.register_component::<CameraRenderOverrides>("CameraRenderOverrides");
    let mut registry = NodeComponentRegistry::new();
    register_camera_render_overrides_descriptor(&mut registry);

    let asset_id = AssetId::from_stable_name("camera-override-test-asset");
    let mut overrides = CameraRenderOverrides::default();
    overrides.set_feature_enabled("acacia::depth_of_field", true);
    overrides.set_feature_enabled("acacia::bloom", false);
    let cases = [
        ("bool_k", SettingValue::Bool(true)),
        ("i32_k", SettingValue::I32(-42)),
        ("u32_k", SettingValue::U32(99)),
        ("f32_k", SettingValue::F32(0.75)),
        ("vec2_k", SettingValue::Vec2(Vec2::new(1.5, -2.5))),
        ("vec3_k", SettingValue::Vec3(Vec3::new(1.0, 2.0, 3.0))),
        ("vec4_k", SettingValue::Vec4(Vec4::new(0.5, 1.5, 2.5, 3.5))),
        ("color_k", SettingValue::Color(Color::new(0.25, 0.5, 0.75, 1.0))),
        ("enum_k", SettingValue::Enum(2)),
        ("asset_k", SettingValue::AssetReference(asset_id)),
        ("name_k", SettingValue::NameReference("custom_tag".to_owned())),
    ];
    for (key, value) in &cases {
        overrides.set_feature_setting("custom::fx", *key, value.clone());
    }

    let entity = world.spawn();
    world.add_component(entity, overrides.clone());
    let descriptor = registry
        .get_by_name("CameraRenderOverrides")
        .expect("CameraRenderOverrides descriptor must register");
    descriptor.component_descriptor.validate().unwrap();
    let encoded = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("serialized CameraRenderOverrides");

    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &encoded).unwrap();
    let round_tripped = world.get_component::<CameraRenderOverrides>(loaded).unwrap();
    assert_eq!(*round_tripped, overrides);

    let toml_text = toml::to_string(&overrides).unwrap();
    let from_toml: CameraRenderOverrides = toml::from_str(&toml_text).unwrap();
    assert_eq!(from_toml, overrides);
}

#[test]
fn setting_value_binary_wire_round_trip_and_validation() {
    let valid_values = [
        SettingValue::Bool(false),
        SettingValue::I32(-7),
        SettingValue::U32(12),
        SettingValue::F32(2.25),
        SettingValue::Vec2(Vec2::new(-1.0, 4.0)),
        SettingValue::Vec3(Vec3::new(1.0, 2.0, 3.0)),
        SettingValue::Vec4(Vec4::new(1.0, 2.0, 3.0, 4.0)),
        SettingValue::Color(Color::new(0.1, 0.2, 0.3, 0.4)),
        SettingValue::Enum(3),
        SettingValue::AssetReference(AssetId::NIL),
        SettingValue::AssetReference(AssetId::from_stable_name("wire-asset")),
        SettingValue::NameReference("sky_profile".to_owned()),
    ];
    for value in valid_values {
        let kind = value.kind();
        let tag = setting_value_kind_to_u8(kind);
        assert_eq!(setting_value_kind_from_u8(tag), Some(kind));
        let wire = setting_value_to_binary_value(&value).unwrap();
        let bytes = acacia_binary::binary_value::encode(&wire).unwrap();
        let decoded_wire = acacia_binary::binary_value::decode(&bytes).unwrap();
        let decoded = setting_value_from_binary_value(kind, &decoded_wire).unwrap();
        assert_eq!(decoded, value);
    }

    assert!(check_feature_id("  ").is_err());
    assert!(check_setting_key("").is_err());
    assert!(check_setting_value(&SettingValue::F32(f32::NAN)).is_err());
    assert!(check_setting_value(&SettingValue::Vec2(Vec2::new(f32::INFINITY, 0.0))).is_err());
    assert!(check_setting_value(&SettingValue::Color(Color::new(1.5, 0.0, 0.0, 1.0))).is_err());
    assert_eq!(setting_value_kind_from_u8(255), None);
}

#[test]
fn bit_eq_converges_for_nan_values() {
    let mut a = CameraRenderOverrides::default();
    a.set_feature_setting("acacia::bloom", "threshold", SettingValue::F32(f32::NAN));
    let mut b = CameraRenderOverrides::default();
    b.set_feature_setting("acacia::bloom", "threshold", SettingValue::F32(f32::NAN));
    assert!(camera_render_overrides_bit_eq(&a, &b));
    b.set_feature_setting("acacia::bloom", "threshold", SettingValue::F32(1.0));
    assert!(!camera_render_overrides_bit_eq(&a, &b));
}

static CONSTRUCT_COUNT: AtomicUsize = AtomicUsize::new(0);

struct ConfigurableTestFeature {
    gain: f32,
}

impl AcaciaRenderFeature for ConfigurableTestFeature {
    fn id(&self) -> &'static str {
        "test::configurable"
    }

    fn name(&self) -> &str {
        "Configurable"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::PostProcessing)
    }

    fn add_passes(&self, _graph: &mut RenderGraph, _ctx: &RenderGraphContext<'_>) {}
}

impl NativeRenderFeature for ConfigurableTestFeature {
    fn settings_schema(&self) -> SettingSchema {
        SettingSchema::new(self.id().to_owned(), vec![f32_field("gain", 1.0, Some(0.0), None)]).unwrap()
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        self.gain = setting_f32(settings, "gain")?;
        Ok(())
    }
}

#[test]
fn resolve_output_pipeline_applies_overrides_and_caches_reconstructed_features() {
    CONSTRUCT_COUNT.store(0, Ordering::SeqCst);
    let mut world = World::new();
    world.register_component::<CameraRenderOverrides>("CameraRenderOverrides");

    let mut registry = RenderFeatureConstructorRegistry::new();
    registry.register(
        RenderFeatureDescriptor::from_feature(&ConfigurableTestFeature { gain: 1.0 }, "TestConfigurableAsset"),
        |_kind| {
            CONSTRUCT_COUNT.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(ConfigurableTestFeature { gain: 1.0 }))
        },
    );
    world.insert_resource(registry);

    let mut renderer = AcaciaRenderer::new();
    renderer.add_feature_enabled(Box::new(ConfigurableTestFeature { gain: 1.0 }), false);
    world.insert_resource(renderer);

    let camera = world.spawn();
    let mut overrides = CameraRenderOverrides::default();
    overrides.set_feature_enabled("test::configurable", true);
    overrides.set_feature_setting("test::configurable", "gain", SettingValue::F32(2.5));
    world.add_component(camera, overrides);

    let output = RenderOutputDescriptor::new(Some(camera), None).with_kind(Some(CameraSourceKind::Camera3D));

    crate::driver::install_output_context_for_test(&mut world, &output);
    let first = crate::driver::resolve_output_pipeline(&mut world, None, Some(CameraSourceKind::Camera3D));
    assert!(first.feature_info()[0].enabled);
    assert_eq!(CONSTRUCT_COUNT.load(Ordering::SeqCst), 1);

    let second = crate::driver::resolve_output_pipeline(&mut world, None, Some(CameraSourceKind::Camera3D));
    assert!(second.feature_info()[0].enabled);
    assert_eq!(
        CONSTRUCT_COUNT.load(Ordering::SeqCst),
        1,
        "repeated frames with identical camera overrides must reuse cached feature instance"
    );

    // Disabling the CameraRenderOverrides component suppresses its overrides.
    world.set_component_enabled::<CameraRenderOverrides>(camera, false);
    crate::driver::install_output_context_for_test(&mut world, &output);
    let disabled = crate::driver::resolve_output_pipeline(&mut world, None, Some(CameraSourceKind::Camera3D));
    assert!(!disabled.feature_info()[0].enabled);
}

/// A world whose renderer holds the configurable feature, with a registry
/// that counts the instances it builds.
fn counting_override_world() -> (World, std::sync::Arc<AtomicUsize>) {
    let built = std::sync::Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    world.register_component::<CameraRenderOverrides>("CameraRenderOverrides");
    let mut registry = RenderFeatureConstructorRegistry::new();
    let counter = std::sync::Arc::clone(&built);
    registry.register(
        RenderFeatureDescriptor::from_feature(&ConfigurableTestFeature { gain: 1.0 }, "TestConfigurableAsset"),
        move |_kind| {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(ConfigurableTestFeature { gain: 1.0 }))
        },
    );
    world.insert_resource(registry);
    let mut renderer = AcaciaRenderer::new();
    renderer.add_feature(Box::new(ConfigurableTestFeature { gain: 1.0 }));
    world.insert_resource(renderer);
    (world, built)
}

fn camera_with_gain(world: &mut World, gain: f32) -> acacia_core::Entity {
    let camera = world.spawn();
    let mut overrides = CameraRenderOverrides::default();
    overrides.set_feature_setting("test::configurable", "gain", SettingValue::F32(gain));
    world.add_component(camera, overrides);
    camera
}

fn render_camera(world: &mut World, camera: acacia_core::Entity) {
    let output = RenderOutputDescriptor::new(Some(camera), None).with_kind(Some(CameraSourceKind::Camera3D));
    crate::driver::install_output_context_for_test(world, &output);
    crate::driver::resolve_output_pipeline(world, None, Some(CameraSourceKind::Camera3D));
}

fn cached_features(world: &World) -> usize {
    world
        .get_resource::<CameraOverrideFeatureCache>()
        .map_or(0, |cache| cache.entries.len())
}

#[test]
fn an_override_that_changes_each_frame_keeps_only_the_instance_in_use() {
    let (mut world, built) = counting_override_world();
    let camera = camera_with_gain(&mut world, 0.0);

    for frame in 1..=4_u8 {
        world
            .get_component_mut::<CameraRenderOverrides>(camera)
            .unwrap()
            .set_feature_setting("test::configurable", "gain", SettingValue::F32(f32::from(frame)));
        render_camera(&mut world, camera);
        end_camera_override_frame(&mut world);
        assert_eq!(cached_features(&world), 1, "frame {frame}");
    }
    assert_eq!(built.load(Ordering::SeqCst), 4);
}

#[test]
fn cameras_with_their_own_settings_keep_their_instances_across_frames() {
    let (mut world, built) = counting_override_world();
    let first = camera_with_gain(&mut world, 2.0);
    let second = camera_with_gain(&mut world, 3.0);

    for _ in 0..3 {
        render_camera(&mut world, first);
        render_camera(&mut world, second);
        end_camera_override_frame(&mut world);
    }
    end_camera_override_frame(&mut world);
    render_camera(&mut world, first);
    render_camera(&mut world, second);

    assert_eq!(cached_features(&world), 2);
    assert_eq!(
        built.load(Ordering::SeqCst),
        2,
        "a frame that renders nothing keeps the instances"
    );
}
