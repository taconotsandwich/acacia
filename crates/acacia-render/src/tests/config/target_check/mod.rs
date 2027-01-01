use acacia_binary::Table;
use acacia_core::AssetId;
use acacia_loader::BakedRenderer;
use acacia_rhi::{Fact, GraphicsFeatures, GraphicsLimits};

use super::*;
use crate::config::RenderFeatureDescriptor;
use crate::{AcaciaRenderFeature, AcaciaRenderFeatureConfig, RenderingPaths};

/// A feature that draws only where the device has `needs`, and that the
/// rendering paths in `required_by` cannot draw without.
struct Needs {
    id: &'static str,
    needs: GraphicsFeatures,
    required_by: RenderingPaths,
}

impl AcaciaRenderFeature for Needs {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &str {
        self.id
    }
    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
}

impl crate::engine::NativeRenderFeature for Needs {
    fn supported_on(&self, capabilities: &GraphicsCapabilities) -> bool {
        capabilities.features.contains(self.needs)
    }
    fn required_by(&self) -> RenderingPaths {
        self.required_by
    }
}

fn registry(features: &[(&'static str, GraphicsFeatures, RenderingPaths)]) -> RenderFeatureConstructorRegistry {
    let mut registry = RenderFeatureConstructorRegistry::new();
    for &(id, needs, required_by) in features {
        registry.register(RenderFeatureDescriptor::new(id, "NeedsFeatureAsset"), move |_kind| {
            Ok(Box::new(Needs { id, needs, required_by }))
        });
    }
    registry
}

fn renderer(name: &str, asset_type: &str, rendering_path: Option<i64>, features: &[&str]) -> BakedRenderer {
    let config = AcaciaRendererConfig {
        asset_type: Some(asset_type.to_string()),
        rendering_path,
        settings: Table::new(),
        features: features
            .iter()
            .map(|id| AcaciaRenderFeatureConfig {
                id: (*id).to_string(),
                enabled: true,
                settings: Table::new(),
                event: None,
                order: None,
            })
            .collect(),
        drawn_pass_tags: Vec::new(),
    };
    BakedRenderer {
        id: AssetId::from_stable_name(name),
        pipeline: config.to_binary().unwrap(),
    }
}

fn manifest(renderers: Vec<BakedRenderer>) -> RendererManifest {
    RendererManifest {
        renderers,
        ..RendererManifest::default()
    }
}

fn device(features: GraphicsFeatures) -> GraphicsCapabilities {
    GraphicsCapabilities {
        features,
        limits: GraphicsLimits::default(),
        formats: Vec::new(),
        timestamp_period_picoseconds: Fact::Unavailable,
    }
}

#[test]
fn each_feature_the_device_cannot_draw_is_reported_once() {
    let registry = registry(&[
        (
            "test::indirect",
            GraphicsFeatures::MULTI_DRAW_INDIRECT,
            RenderingPaths::NONE,
        ),
        ("test::plain", GraphicsFeatures::empty(), RenderingPaths::NONE),
    ]);
    let manifest = manifest(vec![
        renderer(
            "forward",
            "acacia.render.renderer3d",
            Some(0),
            &["test::plain", "test::indirect"],
        ),
        renderer("deferred", "acacia.render.renderer3d", None, &["test::indirect"]),
        renderer("sprites", "acacia.render.renderer2d", None, &["test::indirect"]),
    ]);

    let floor = check_renderers_on(&manifest, &registry, &device(GraphicsFeatures::empty())).unwrap();
    let able = check_renderers_on(&manifest, &registry, &device(GraphicsFeatures::MULTI_DRAW_INDIRECT)).unwrap();

    assert_eq!(
        floor,
        [RenderFeatureDiagnostic::UnsupportedOnDevice {
            feature: "test::indirect"
        }]
    );
    assert!(able.is_empty(), "{able:?}");
}

#[test]
fn a_feature_no_package_constructs_is_left_unchecked() {
    let manifest = manifest(vec![renderer(
        "forward",
        "acacia.render.renderer3d",
        Some(0),
        &["test::elsewhere"],
    )]);

    let diagnostics = check_renderers_on(&manifest, &registry(&[]), &device(GraphicsFeatures::empty())).unwrap();

    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn dropping_a_feature_the_rendering_path_cannot_draw_without_is_an_error() {
    let required = RenderingPaths::only(RenderingPath::Deferred);
    let registry = registry(&[("test::gbuffer", GraphicsFeatures::MULTI_DRAW_INDIRECT, required)]);
    let deferred = renderer("deferred", "acacia.render.renderer3d", None, &["test::gbuffer"]);
    let forward = renderer("forward", "acacia.render.renderer3d", Some(0), &["test::gbuffer"]);
    let floor = device(GraphicsFeatures::empty());

    let error = check_renderers_on(&manifest(vec![deferred.clone()]), &registry, &floor).unwrap_err();
    let on_forward = check_renderers_on(&manifest(vec![forward]), &registry, &floor).unwrap();

    assert!(
        matches!(
            error,
            ProjectRendererCompileError::CompileRenderer {
                id,
                source: RenderConfigError::RequiredFeatureUnsupported {
                    feature: "test::gbuffer",
                    path: RenderingPath::Deferred,
                },
            } if id == deferred.id
        ),
        "{error:?}"
    );
    assert_eq!(
        on_forward,
        [RenderFeatureDiagnostic::UnsupportedOnDevice {
            feature: "test::gbuffer"
        }]
    );
}

#[test]
fn the_webgpu_floor_reports_what_core_webgpu_lacks() {
    let registry = registry(&[
        ("test::f16", GraphicsFeatures::SHADER_F16, RenderingPaths::NONE),
        (
            "test::indirect",
            GraphicsFeatures::MULTI_DRAW_INDIRECT,
            RenderingPaths::NONE,
        ),
    ]);
    let manifest = manifest(vec![renderer(
        "forward",
        "acacia.render.renderer3d",
        Some(0),
        &["test::indirect", "test::f16"],
    )]);

    let diagnostics = check_renderers_on_webgpu(&manifest, &registry).unwrap();

    assert_eq!(
        diagnostics,
        [RenderFeatureDiagnostic::UnsupportedOnDevice { feature: "test::f16" }]
    );
}
