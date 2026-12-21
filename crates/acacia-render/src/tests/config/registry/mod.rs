use std::sync::{Arc as SharedArc, Mutex};

use acacia_binary::Value;
use acacia_core::{SettingBlend, SettingBlock, SettingField, SettingValue, SettingValueKind};

use super::*;
use crate::AcaciaRenderFeature;
use crate::AcaciaRenderFeatureConfig;
use crate::config::FeatureSettingError;
use crate::config::settings::setting_u32;

/// A stand-in among the post effects, where features at the same order
/// draw by id.
struct StubFeature {
    id: &'static str,
}

impl AcaciaRenderFeature for StubFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn event(&self) -> Option<crate::RenderPassEvent> {
        Some(crate::RenderPassEvent::PostProcessing)
    }
    fn name(&self) -> &str {
        self.id
    }
    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
}

impl crate::engine::NativeRenderFeature for StubFeature {}

type StubResult = Result<Box<dyn crate::engine::NativeRenderFeature>, Box<dyn std::error::Error + Send + Sync>>;

fn stub_constructor(id: &'static str) -> impl Fn(CameraSourceKind) -> StubResult + Send + Sync + 'static {
    move |_context| Ok(Box::new(StubFeature { id }) as Box<dyn crate::engine::NativeRenderFeature>)
}

fn stub(id: &'static str) -> RenderFeatureDescriptor {
    RenderFeatureDescriptor::new(id, "StubFeatureAsset")
}

fn pipeline_config(features: Vec<AcaciaRenderFeatureConfig>) -> AcaciaRendererConfig {
    AcaciaRendererConfig {
        asset_type: None,
        rendering_path: None,
        settings: Table::new(),
        features,
        drawn_pass_tags: Vec::new(),
    }
}

fn feature_config(id: &str) -> AcaciaRenderFeatureConfig {
    AcaciaRenderFeatureConfig {
        id: id.to_string(),
        enabled: true,
        settings: Table::new(),
        event: None,
        order: None,
    }
}

#[test]
fn construct_builds_registered_feature_and_rejects_unknown() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    assert!(!registry.contains("acacia::tonemap"));
    registry.register(stub("acacia::tonemap"), stub_constructor("acacia::tonemap"));
    assert!(registry.contains("acacia::tonemap"));

    let feature = registry
        .construct("acacia::tonemap", &Table::new(), CameraSourceKind::Camera3D)
        .expect("registered feature constructs");
    assert_eq!(feature.id(), "acacia::tonemap");

    let err = registry
        .construct("acacia::missing", &Table::new(), CameraSourceKind::Camera3D)
        .map(|_| ())
        .unwrap_err();
    assert!(
        matches!(err, RenderConfigError::UnknownFeatureId { ref id } if id == "acacia::missing"),
        "unexpected error: {err}"
    );
}

#[test]
fn apply_merges_config_into_pipeline() {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    let mut registry = RenderFeatureConstructorRegistry::new();
    registry.register(stub("acacia::tonemap"), stub_constructor("acacia::tonemap"));
    world.insert_resource(registry);

    let config = pipeline_config(vec![feature_config("acacia::tonemap")]);
    apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    let pipeline = world.get_resource::<AcaciaRenderer>().expect("pipeline reinserted");
    assert_eq!(pipeline.feature_count(), 1);
    assert!(pipeline.has_feature("acacia::tonemap"));
}

#[test]
fn apply_reports_missing_registry() {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());

    let config = pipeline_config(vec![]);
    let err = apply_authored_pipeline(&mut world, &config).unwrap_err();
    assert!(
        matches!(err, RenderConfigError::MissingConstructorRegistry),
        "unexpected error: {err}"
    );
    // The pipeline is removed before the registry is read, so it must be
    // reinserted even on this error path.
    assert!(world.get_resource::<AcaciaRenderer>().is_some());
}

#[test]
fn apply_reports_missing_pipeline() {
    let mut world = World::new();
    let mut registry = RenderFeatureConstructorRegistry::new();
    registry.register(stub("acacia::tonemap"), stub_constructor("acacia::tonemap"));
    world.insert_resource(registry);

    let config = pipeline_config(vec![]);
    let err = apply_authored_pipeline(&mut world, &config).unwrap_err();
    assert!(
        matches!(err, RenderConfigError::MissingPipeline),
        "unexpected error: {err}"
    );
}

#[test]
fn failed_apply_leaves_pipeline_untouched() {
    let mut world = World::new();
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(StubFeature {
        id: "acacia::composite",
    }));
    world.insert_resource(pipeline);

    // Registry is present but the referenced feature is deliberately absent.
    world.insert_resource(RenderFeatureConstructorRegistry::new());

    let config = pipeline_config(vec![feature_config("acacia::unregistered")]);
    let err = apply_authored_pipeline(&mut world, &config).unwrap_err();
    assert!(
        matches!(
            err,
            RenderConfigError::FeatureBuildFailed { ref source }
                if matches!(
                    source.downcast_ref::<RenderConfigError>(),
                    Some(RenderConfigError::UnknownFeatureId { id }) if id == "acacia::unregistered"
                )
        ),
        "unexpected error: {err}"
    );

    let pipeline = world
        .get_resource::<AcaciaRenderer>()
        .expect("pipeline still present after failed apply");
    assert_eq!(pipeline.feature_count(), 1);
    assert!(pipeline.has_feature("acacia::composite"));
    assert!(!pipeline.has_feature("acacia::unregistered"));
}

#[test]
fn ensure_in_is_idempotent_and_preserves_registrations() {
    let mut world = World::new();
    RenderFeatureConstructorRegistry::ensure_in(&mut world)
        .register(stub("acacia::tonemap"), stub_constructor("acacia::tonemap"));
    // A second ensure_in must not clobber the constructor registered above.
    let registry = RenderFeatureConstructorRegistry::ensure_in(&mut world);
    assert!(registry.contains("acacia::tonemap"));
}

/// A feature with one setting, `samples`, that records each value applied
/// to it.
struct SampledFeature {
    applied: SharedArc<Mutex<Vec<u32>>>,
}

impl AcaciaRenderFeature for SampledFeature {
    fn id(&self) -> &'static str {
        "package::sampled"
    }
    fn event(&self) -> Option<crate::RenderPassEvent> {
        Some(crate::RenderPassEvent::PostProcessing)
    }
    fn name(&self) -> &str {
        "Sampled"
    }
    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
}

impl crate::engine::NativeRenderFeature for SampledFeature {
    fn settings_schema(&self) -> SettingSchema {
        sampled_schema()
    }
    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        let samples = setting_u32(settings, "samples")?;
        if samples == 3 {
            return Err(FeatureSettingError::UnsupportedValue {
                key: "samples".to_owned(),
                reason: "three samples".to_owned(),
            });
        }
        self.applied.lock().expect("applied lock").push(samples);
        Ok(())
    }
}

fn sampled_schema() -> SettingSchema {
    SettingSchema::new(
        "package::sampled".to_owned(),
        vec![
            SettingField::new(
                "samples".to_owned(),
                SettingValueKind::U32,
                SettingValue::U32(8),
                SettingBlend::Step,
                "Samples".to_owned(),
                String::new(),
                Some(acacia_core::SettingRange::new(Some(1.0), Some(64.0)).expect("range")),
                Vec::new(),
                None,
                None,
                Vec::new(),
            )
            .expect("field"),
        ],
    )
    .expect("schema")
}

fn sampled_registry(applied: &SharedArc<Mutex<Vec<u32>>>) -> RenderFeatureConstructorRegistry {
    let mut registry = RenderFeatureConstructorRegistry::new();
    let applied = SharedArc::clone(applied);
    registry.register(
        RenderFeatureDescriptor::new("package::sampled", "SampledFeatureAsset").with_settings(sampled_schema()),
        move |_kind| {
            Ok(Box::new(SampledFeature {
                applied: SharedArc::clone(&applied),
            }) as Box<dyn crate::engine::NativeRenderFeature>)
        },
    );
    registry
}

fn samples(count: i64) -> Table {
    Table::from([("samples".to_owned(), Value::Integer(count))])
}

#[test]
fn construct_applies_the_settings_read_against_the_schema() {
    let applied = SharedArc::new(Mutex::new(Vec::new()));
    let registry = sampled_registry(&applied);

    registry
        .construct("package::sampled", &samples(16), CameraSourceKind::Camera3D)
        .expect("valid settings construct");
    registry
        .construct("package::sampled", &Table::new(), CameraSourceKind::Camera2D)
        .expect("defaults construct");

    assert_eq!(*applied.lock().expect("applied lock"), vec![16, 8]);
}

#[test]
fn construct_refuses_a_setting_outside_the_schema_or_its_rules() {
    let applied = SharedArc::new(Mutex::new(Vec::new()));
    let registry = sampled_registry(&applied);

    let unknown = Table::from([("radius".to_owned(), Value::Float(1.0))]);
    let err = registry
        .construct("package::sampled", &unknown, CameraSourceKind::Camera3D)
        .map(|_| ())
        .unwrap_err();
    assert!(
        matches!(
            &err,
            RenderConfigError::InvalidFeatureSettings {
                source: FeatureSettingError::UnknownSetting { schema, key },
                ..
            } if schema == "package::sampled" && key == "radius"
        ),
        "unexpected error: {err}"
    );
    for refused in [
        samples(0),
        samples(65),
        Table::from([("samples".to_owned(), Value::Float(2.5))]),
    ] {
        let err = registry
            .construct("package::sampled", &refused, CameraSourceKind::Camera3D)
            .map(|_| ())
            .unwrap_err();
        assert!(
            matches!(
                &err,
                RenderConfigError::InvalidFeatureSettings {
                    source: FeatureSettingError::InvalidValue { key, .. },
                    ..
                } if key == "samples"
            ),
            "unexpected error: {err}"
        );
    }
    let err = registry
        .construct("package::sampled", &samples(3), CameraSourceKind::Camera3D)
        .map(|_| ())
        .unwrap_err();
    assert!(
        matches!(
            &err,
            RenderConfigError::InvalidFeatureSettings {
                source: FeatureSettingError::UnsupportedValue { .. },
                ..
            }
        ),
        "unexpected error: {err}"
    );
    assert!(applied.lock().expect("applied lock").is_empty());
}

#[test]
fn applying_a_renderer_again_applies_its_settings_to_the_live_renderer() {
    let applied = SharedArc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    world.insert_resource(sampled_registry(&applied));

    for count in [4, 32] {
        let mut feature = feature_config("package::sampled");
        feature.settings = samples(count);
        apply_authored_pipeline(&mut world, &pipeline_config(vec![feature])).expect("apply succeeds");
    }

    assert_eq!(*applied.lock().expect("applied lock"), vec![4, 32]);
    assert!(world.resource::<AcaciaRenderer>().has_feature("package::sampled"));
}

#[test]
fn descriptors_list_by_id_and_resolve_asset_types_with_or_without_a_namespace() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    registry.register(stub("package::zeta"), stub_constructor("package::zeta"));
    registry.register(
        RenderFeatureDescriptor::new("package::alpha", "AlphaFeatureAsset"),
        stub_constructor("package::alpha"),
    );

    let ids: Vec<_> = registry
        .descriptors()
        .iter()
        .map(|descriptor| descriptor.id())
        .collect();
    assert_eq!(ids, ["package::alpha", "package::zeta"]);
    for asset_type in ["AlphaFeatureAsset", "Game.Rendering.AlphaFeatureAsset"] {
        assert_eq!(
            registry
                .descriptor_for_asset_type(asset_type)
                .map(RenderFeatureDescriptor::id),
            Some("package::alpha"),
            "{asset_type}"
        );
    }
    assert!(registry.descriptor_for_asset_type("MissingFeatureAsset").is_none());
    assert_eq!(
        registry
            .descriptor("package::zeta")
            .map(RenderFeatureDescriptor::asset_type),
        Some("StubFeatureAsset")
    );
}

#[test]
fn renderer_settings_are_described_per_camera_kind() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    registry.register_renderer_settings(CameraSourceKind::Camera2D, sampled_schema());

    assert_eq!(
        registry
            .renderer_settings(CameraSourceKind::Camera2D)
            .map(|schema| schema.type_name.as_str()),
        Some("package::sampled")
    );
    assert!(registry.renderer_settings(CameraSourceKind::Camera3D).is_none());
}
