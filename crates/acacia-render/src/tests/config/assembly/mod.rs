use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use acacia_binary::{Table, Value};
use acacia_core::AssetReferenceResolution;
use acacia_loader::BakedRenderer;

use super::*;
use crate::config::RenderFeatureDescriptor;
use crate::graph::RhiRenderGraph;
use crate::{AcaciaRenderFeature, AcaciaRenderFeatureConfig, RenderPassEvent, RenderingPath, RenderingPaths};

#[path = "logs.rs"]
mod logs;
#[path = "order.rs"]
mod order;
#[path = "quality.rs"]
mod quality;

/// A feature that only has to be present, drawn among the post effects. One
/// the device cannot draw says so, and one that draws on one path only says
/// that.
struct Presence {
    id: &'static str,
    supported: bool,
    paths: RenderingPaths,
}

impl AcaciaRenderFeature for Presence {
    fn id(&self) -> &'static str {
        self.id
    }
    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::PostProcessing)
    }
    fn name(&self) -> &str {
        self.id
    }
    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
    fn rendering_paths(&self) -> RenderingPaths {
        self.paths
    }
}

impl crate::engine::NativeRenderFeature for Presence {
    fn supported_on(&self, _capabilities: &GraphicsCapabilities) -> bool {
        self.supported
    }
}

fn presence(id: &'static str) -> Box<dyn crate::engine::NativeRenderFeature> {
    Box::new(Presence {
        id,
        supported: true,
        paths: RenderingPaths::ALL,
    })
}

/// A registry that builds a [`presence`] feature for each of `ids`, the
/// 2D layer `acacia::sprites` serving Camera2D alone.
fn presence_registry(ids: &[&'static str]) -> RenderFeatureConstructorRegistry {
    let mut registry = RenderFeatureConstructorRegistry::new();
    for &id in ids {
        let mut descriptor = RenderFeatureDescriptor::new(id, "PresenceFeatureAsset");
        if id == "acacia::sprites" {
            descriptor = descriptor.with_kinds(&[CameraSourceKind::Camera2D]);
        }
        registry.register(descriptor, move |_kind| Ok(presence(id)));
    }
    registry
}

fn renderer_config(asset_type: &str, features: &[&str]) -> AcaciaRendererConfig {
    AcaciaRendererConfig {
        asset_type: Some(asset_type.to_string()),
        rendering_path: None,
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
    }
}

fn bake(name: &str, config: &AcaciaRendererConfig) -> BakedRenderer {
    BakedRenderer {
        id: AssetId::from_stable_name(name),
        pipeline: config.to_binary().expect("a renderer config encodes"),
    }
}

fn baked(name: &str, asset_type: &str, features: &[&str]) -> BakedRenderer {
    bake(name, &renderer_config(asset_type, features))
}

fn manifest(
    renderers: &[&BakedRenderer],
    default_camera3d: Option<&BakedRenderer>,
    default_camera2d: Option<&BakedRenderer>,
) -> RendererManifest {
    RendererManifest {
        renderers: renderers.iter().map(|renderer| (*renderer).clone()).collect(),
        defaults: default_camera3d
            .into_iter()
            .chain(default_camera2d)
            .map(|renderer| renderer.id)
            .collect(),
        quality_levels: Vec::new(),
    }
}

fn ids(pipeline: &AcaciaRenderer) -> Vec<(&'static str, bool)> {
    pipeline
        .feature_info()
        .into_iter()
        .map(|info| (info.id, info.enabled))
        .collect()
}

fn capabilities() -> GraphicsCapabilities {
    GraphicsCapabilities {
        features: acacia_rhi::GraphicsFeatures::empty(),
        limits: acacia_rhi::GraphicsLimits::default(),
        formats: Vec::new(),
        timestamp_period_picoseconds: acacia_rhi::Fact::Unavailable,
    }
}

#[test]
fn an_empty_manifest_leaves_a_world_without_renderers_as_it_was() {
    let mut world = World::new();

    let diagnostics = assemble_renderers(&mut world, &RendererManifest::default()).expect("nothing to compose");

    assert!(diagnostics.is_empty());
    assert!(world.get_resource::<AcaciaRenderer>().is_none());
}

#[test]
fn a_malformed_baked_renderer_is_an_error() {
    let id = AssetId::from_stable_name("malformed-renderer");
    let manifest = RendererManifest {
        renderers: vec![BakedRenderer {
            id,
            pipeline: vec![0xFF, 0x00, 0x13, 0x37],
        }],
        defaults: vec![id],
        quality_levels: Vec::new(),
    };
    let mut world = World::new();

    let error = assemble_renderers(&mut world, &manifest).expect_err("a malformed payload fails");

    assert!(
        matches!(
            error,
            RenderConfigError::Binary(acacia_binary::BinaryError::Deserialize(_))
        ),
        "the error must report a malformed payload, got {error}"
    );
}

#[test]
fn a_baked_renderer_without_a_registry_is_an_error_that_changes_nothing() {
    let default = baked("default-3d", "acacia.render.renderer3d", &[]);
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());

    let error = assemble_renderers(&mut world, &manifest(&[&default], Some(&default), None))
        .expect_err("a build without the registry fails");

    assert!(
        matches!(error, RenderConfigError::MissingConstructorRegistry),
        "the error must report the missing registry, got {error}"
    );
    assert!(world.get_resource::<CameraRenderers>().is_none());
}

#[test]
fn other_baked_renderers_of_the_live_kind_compose_onto_the_plugin_baseline() {
    // The default 3D renderer adds bloom to the live renderer and a second 3D
    // renderer adds tonemap. With no renderer of its own, the Camera2D kind
    // draws with the live renderer, which belongs to Camera3D, so the 2D
    // renderer is left out: it would not merge onto a renderer with no 2D
    // pass.
    let default = baked("default-3d", "acacia.render.renderer3d", &["acacia::bloom"]);
    let tonemapped = baked("tonemapped-3d", "acacia.render.renderer3d", &["acacia::tonemap"]);
    let sprites = baked("sprites-2d", "acacia.render.renderer2d", &["acacia::sprites"]);
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    world.insert_resource(presence_registry(&[
        "acacia::bloom",
        "acacia::tonemap",
        "acacia::sprites",
    ]));

    assemble_renderers(
        &mut world,
        &manifest(&[&default, &tonemapped, &sprites], Some(&default), Some(&sprites)),
    )
    .expect("every renderer of the live kind composes");

    let live = world.resource::<AcaciaRenderer>();
    assert!(live.has_feature("acacia::bloom"));
    assert!(!live.has_feature("acacia::tonemap"));
    let renderers = world.resource::<CameraRenderers>();
    let second = renderers
        .renderer(tonemapped.id)
        .expect("the second 3D renderer is composed");
    assert!(second.has_feature("acacia::tonemap"));
    assert!(
        !second.has_feature("acacia::bloom"),
        "a camera renderer composes onto the plugin baseline, not the default renderer"
    );
    assert!(
        renderers.renderer(default.id).is_none(),
        "the default renderer draws through the live renderer"
    );
    assert!(renderers.renderer(sprites.id).is_none());
    assert_eq!(
        renderers.resolve(None, Some(CameraSourceKind::Camera3D)),
        AssetReferenceResolution::ProjectDefault(default.id)
    );
}

#[test]
fn a_kind_with_its_own_renderer_takes_its_default_in_place() {
    let main = baked("main-3d", "acacia.render.renderer3d", &["acacia::bloom"]);
    let sprites = baked("default-2d", "acacia.render.renderer2d", &["acacia::sprites"]);
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    let mut renderers = CameraRenderers::default();
    let mut builtin_2d = AcaciaRenderer::new();
    builtin_2d.add_feature(presence("builtin-2d"));
    builtin_2d.add_feature(presence("acacia::sprites"));
    renderers.insert_kind(CameraSourceKind::Camera2D, builtin_2d);
    world.insert_resource(renderers);
    world.insert_resource(presence_registry(&["acacia::bloom", "acacia::sprites"]));

    assemble_renderers(&mut world, &manifest(&[&main, &sprites], Some(&main), Some(&sprites))).unwrap();

    let renderers = world.resource::<CameraRenderers>();
    assert_eq!(
        renderers.resolve(None, Some(CameraSourceKind::Camera2D)),
        AssetReferenceResolution::ProjectDefault(sprites.id)
    );
    assert_eq!(
        renderers.resolve(None, Some(CameraSourceKind::Camera3D)),
        AssetReferenceResolution::ProjectDefault(main.id)
    );
    assert!(renderers.renderer(sprites.id).is_none());
    let pipeline = renderers.kind_renderer(CameraSourceKind::Camera2D).unwrap();
    assert!(pipeline.has_feature("builtin-2d"));
    assert!(pipeline.has_feature("acacia::sprites"));
    assert!(!pipeline.has_feature("acacia::bloom"));
    assert!(world.resource::<AcaciaRenderer>().has_feature("acacia::bloom"));
}

#[test]
fn a_feature_off_the_rendering_path_is_a_typed_diagnostic() {
    let mut config = renderer_config("acacia.render.renderer3d", &["acacia::deferred_only"]);
    config.rendering_path = Some(crate::engine::rendering_path_authored(RenderingPath::Forward));
    let default = bake("forward-3d", &config);
    let mut world = World::new();
    let mut live = AcaciaRenderer::new();
    live.add_feature(Box::new(Presence {
        id: "acacia::deferred_only",
        supported: true,
        paths: RenderingPaths::only(RenderingPath::Deferred),
    }));
    world.insert_resource(live);
    world.insert_resource(presence_registry(&[]));

    let diagnostics = assemble_renderers(&mut world, &manifest(&[&default], Some(&default), None)).unwrap();

    assert_eq!(
        diagnostics,
        [
            RenderFeatureDiagnostic::NotOnRenderingPath {
                feature: "acacia::deferred_only",
                path: RenderingPath::Forward,
            },
            RenderFeatureDiagnostic::NoLightClusters {
                path: RenderingPath::Forward
            },
        ]
    );
}

#[test]
fn a_feature_the_device_cannot_draw_is_dropped_once_with_a_typed_diagnostic() {
    let other = baked("other-3d", "acacia.render.renderer3d", &[]);
    let unsupported = || {
        Box::new(Presence {
            id: "acacia::needs_more",
            supported: false,
            paths: RenderingPaths::ALL,
        })
    };
    let assembled = |capabilities: Option<&GraphicsCapabilities>| {
        let mut world = World::new();
        let mut live = AcaciaRenderer::new();
        live.add_feature(unsupported());
        live.add_feature(presence("acacia::tonemap"));
        world.insert_resource(live);
        world.insert_resource(presence_registry(&[]));
        let diagnostics = assemble_on(&mut world, &manifest(&[&other], None, None), capabilities).unwrap();
        let live = ids(&world.resource::<AcaciaRenderer>());
        let other = ids(world.resource::<CameraRenderers>().renderer(other.id).unwrap());
        (diagnostics, live, other)
    };

    let (diagnostics, live, composed) = assembled(Some(&capabilities()));
    assert_eq!(
        diagnostics,
        [RenderFeatureDiagnostic::UnsupportedOnDevice {
            feature: "acacia::needs_more"
        }]
    );
    assert_eq!(live, [("acacia::tonemap", true)]);
    assert_eq!(composed, [("acacia::tonemap", true)]);

    let (diagnostics, live, _) = assembled(None);
    assert!(diagnostics.is_empty(), "with no device known every feature stays");
    assert_eq!(live.len(), 2);
}

#[test]
fn two_defaults_of_one_kind_are_an_error_that_changes_nothing() {
    let first = baked("first-3d", "acacia.render.renderer3d", &["acacia::bloom"]);
    let second = baked("second-3d", "acacia.render.renderer3d", &["acacia::tonemap"]);
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    world.insert_resource(presence_registry(&["acacia::bloom", "acacia::tonemap"]));
    let manifest = RendererManifest {
        defaults: vec![first.id, second.id],
        ..manifest(&[&first, &second], None, None)
    };

    let error = assemble_renderers(&mut world, &manifest).expect_err("one kind has one default");

    assert!(
        matches!(
            error,
            RenderConfigError::DuplicateDefaultRenderer {
                kind: CameraSourceKind::Camera3D
            }
        ),
        "the error must name the kind, got {error}"
    );
    assert!(world.get_resource::<CameraRenderers>().is_none());
    assert!(!world.resource::<AcaciaRenderer>().has_feature("acacia::bloom"));
}

#[test]
fn a_kind_applies_its_default_through_its_settings_hooks() {
    struct Applied(Vec<Option<f64>>);
    impl acacia_ecs::Resource for Applied {}
    fn record(world: &mut World, config: &AcaciaRendererConfig) {
        if world.get_resource::<Applied>().is_none() {
            world.insert_resource(Applied(Vec::new()));
        }
        let angle = config.settings.get("isometric_angle").and_then(Value::as_float);
        world.resource_mut::<Applied>().0.push(angle);
    }
    let mut config = renderer_config("acacia.render.renderer2d", &[]);
    config.settings = Table::from([("isometric_angle".to_owned(), Value::Float(30.0))]);
    let iso = bake("iso-2d", &config);
    let main = baked("main-3d", "acacia.render.renderer3d", &[]);
    let mut world = World::new();
    let mut live = AcaciaRenderer::new();
    live.add_feature(presence("acacia::sprites"));
    world.insert_resource(live);
    world.insert_resource(presence_registry(&["acacia::sprites"]));
    let mut renderers = CameraRenderers::default();
    renderers.register_kind_settings(CameraSourceKind::Camera2D, record);
    renderers.register_kind_settings(CameraSourceKind::Camera2D, record);
    world.insert_resource(renderers);

    assemble_renderers(&mut world, &manifest(&[&main], Some(&main), None)).unwrap();
    assert!(
        world.get_resource::<Applied>().is_none(),
        "a kind with no default applies nothing"
    );

    assemble_renderers(&mut world, &manifest(&[&iso], None, Some(&iso))).unwrap();
    assert_eq!(world.resource::<Applied>().0, [Some(30.0)]);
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

type BuildLog = Arc<Mutex<Vec<(&'static str, usize)>>>;

/// Records, each time it builds, its id and the serial of the instance that
/// built, so a test can tell a shared instance from a rebuilt one. Draws
/// among the post effects, by id.
struct ProbeFeature {
    id: &'static str,
    serial: usize,
    log: BuildLog,
}

impl AcaciaRenderFeature for ProbeFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn event(&self) -> Option<crate::RenderPassEvent> {
        Some(crate::RenderPassEvent::PostProcessing)
    }
    fn name(&self) -> &str {
        self.id
    }
    fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |_graph, _world| {
            self.log.lock().unwrap().push((self.id, self.serial));
        });
    }
}

impl crate::engine::NativeRenderFeature for ProbeFeature {}

/// A registry whose constructors number each instance they build from 1, so
/// the plugin baseline's serial 0 instances stay recognisable.
fn probe_registry(log: &BuildLog) -> RenderFeatureConstructorRegistry {
    let serials = Arc::new(AtomicUsize::new(0));
    let mut registry = RenderFeatureConstructorRegistry::new();
    for id in ["acacia::bloom", "acacia::tonemap"] {
        let log = Arc::clone(log);
        let serials = Arc::clone(&serials);
        let intensity = acacia_core::SettingField::new(
            "intensity".to_owned(),
            acacia_core::SettingValueKind::F32,
            acacia_core::SettingValue::F32(1.0),
            acacia_core::SettingBlend::Lerp,
            "Intensity".to_owned(),
            String::new(),
            None,
            Vec::new(),
            None,
            None,
            Vec::new(),
        )
        .unwrap();
        let schema = acacia_core::SettingSchema::new(id.to_owned(), vec![intensity]).unwrap();
        let descriptor = RenderFeatureDescriptor::new(id, "ProbeFeatureAsset").with_settings(schema);
        registry.register(descriptor, move |_kind| {
            Ok(Box::new(ProbeFeature {
                id,
                serial: serials.fetch_add(1, Ordering::Relaxed) + 1,
                log: Arc::clone(&log),
            }) as Box<dyn crate::engine::NativeRenderFeature>)
        });
    }
    registry
}

fn bloom_with_intensity(intensity: f64) -> AcaciaRenderFeatureConfig {
    let mut settings = Table::new();
    settings.insert("intensity".to_string(), Value::Float(intensity));
    AcaciaRenderFeatureConfig {
        settings,
        ..feature_config("acacia::bloom")
    }
}

fn built(pipeline: &AcaciaRenderer, world: &World, log: &BuildLog) -> Vec<(&'static str, usize)> {
    log.lock().unwrap().clear();
    pipeline.build_graph(&mut RhiRenderGraph::new(1, 1), world);
    log.lock().unwrap().clone()
}

#[test]
fn each_camera_renderer_rebuilds_the_features_it_configures_and_shares_the_rest() {
    let log = BuildLog::default();
    let mut world = World::new();
    let mut baseline = AcaciaRenderer::new();
    for id in ["acacia::bloom", "acacia::tonemap"] {
        baseline.add_feature(Box::new(ProbeFeature {
            id,
            serial: 0,
            log: Arc::clone(&log),
        }));
    }
    world.insert_resource(baseline);
    world.insert_resource(probe_registry(&log));

    let soft = bake(
        "soft-bloom-renderer",
        &pipeline_config(vec![bloom_with_intensity(0.5), feature_config("acacia::tonemap")]),
    );
    let strong = bake(
        "strong-bloom-renderer",
        &pipeline_config(vec![bloom_with_intensity(2.0)]),
    );
    assemble_renderers(&mut world, &manifest(&[&soft, &strong], None, None)).expect("both renderers compose");
    let (soft, strong) = (soft.id, strong.id);

    let renderers = world.resource::<CameraRenderers>();
    let soft_build = built(renderers.renderer(soft).unwrap(), &world, &log);
    let strong_build = built(renderers.renderer(strong).unwrap(), &world, &log);
    drop(renderers);
    let live_build = built(&world.resource::<AcaciaRenderer>(), &world, &log);

    // Each renderer that configures bloom gets an instance of its own, so the
    // caches a bloom instance owns are never shared between them; the tonemap
    // neither configures stays the plugin instance.
    assert_eq!(soft_build, [("acacia::bloom", 1), ("acacia::tonemap", 0)]);
    assert_eq!(strong_build, [("acacia::bloom", 2), ("acacia::tonemap", 0)]);
    // Composing a camera renderer leaves the live renderer as it was.
    assert_eq!(live_build, [("acacia::bloom", 0), ("acacia::tonemap", 0)]);
}
