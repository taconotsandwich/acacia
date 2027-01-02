use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_ecs::World;
use acacia_render::config::{RenderFeatureConstructorRegistry, RenderFeatureDescriptor};
use acacia_render::{
    AcaciaRenderFeature, AcaciaRenderer, AcaciaRendererConfig, CameraRenderers, CameraSourceKind, RenderPassEvent,
    RenderingPath, RenderingPaths,
};
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;

static APPLIED_3D: AtomicUsize = AtomicUsize::new(0);
static APPLIED_2D: AtomicUsize = AtomicUsize::new(0);

struct DeferredOnlyFeature(&'static str);

impl AcaciaRenderFeature for DeferredOnlyFeature {
    fn id(&self) -> &'static str {
        self.0
    }

    fn name(&self) -> &str {
        self.0
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::GBuffer)
    }

    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn add_passes(&self, _graph: &mut acacia_render::RenderGraph, _ctx: &acacia_render::RenderGraphContext<'_>) {}
}

impl acacia_render::engine::NativeRenderFeature for DeferredOnlyFeature {}

fn record_3d(_world: &mut World, _config: &AcaciaRendererConfig) {
    APPLIED_3D.fetch_add(1, Ordering::SeqCst);
}

fn record_2d(world: &mut World, config: &AcaciaRendererConfig) {
    APPLIED_2D.fetch_add(1, Ordering::SeqCst);
    assert!(
        world.get_resource::<AcaciaRenderer>().is_some(),
        "the settings apply once the renderer is in place"
    );
    assert_eq!(
        config.settings.get("isometric_angle"),
        Some(&acacia_binary::Value::Float(30.0))
    );
}

fn apply(source: &str) -> StatusCode {
    let value: acacia_binary::Value = toml::from_str(source).expect("test config must parse");
    let payload = acacia_binary::binary_value::encode(&value).unwrap();
    // SAFETY: `payload` is `payload.len()` readable bytes.
    unsafe { acacia_render_pipeline_apply_config(payload.as_ptr(), payload.len() as i32) }
}

struct Camera2DHostFeature;

impl AcaciaRenderFeature for Camera2DHostFeature {
    fn id(&self) -> &'static str {
        "test::camera2d_host"
    }

    fn name(&self) -> &str {
        "Camera2D Host"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Opaques)
    }

    fn add_passes(&self, _graph: &mut acacia_render::RenderGraph, _ctx: &acacia_render::RenderGraphContext<'_>) {}
}

impl acacia_render::engine::NativeRenderFeature for Camera2DHostFeature {}

#[test]
fn applying_a_renderer_applies_the_settings_of_its_camera_kind_only() {
    let mut world = World::new();
    let mut live = AcaciaRenderer::new();
    live.add_feature(Box::new(Camera2DHostFeature));
    world.insert_resource(live);
    let mut registry = RenderFeatureConstructorRegistry::new();
    registry.register(
        RenderFeatureDescriptor::new("test::camera2d_host", "Camera2DHostAsset")
            .with_kinds(&[CameraSourceKind::Camera2D])
            .with_event(RenderPassEvent::Opaques),
        |_| Ok(Box::new(Camera2DHostFeature)),
    );
    world.insert_resource(registry);
    let mut renderers = CameraRenderers::default();
    renderers.register_kind_settings(CameraSourceKind::Camera3D, record_3d);
    renderers.register_kind_settings(CameraSourceKind::Camera2D, record_2d);
    world.insert_resource(renderers);

    enter_world(&mut world, |_| {
        let status = apply("type = \"acacia.render.renderer2d\"\nsettings = { isometric_angle = 30.0 }\n");
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            (APPLIED_3D.load(Ordering::SeqCst), APPLIED_2D.load(Ordering::SeqCst)),
            (0, 1)
        );

        let refused = apply("type = \"acacia.render.renderer3d\"\n[[features]]\nid = \"acacia::unknown\"\n");
        assert_eq!(refused, StatusCode::InvalidArgument);
        assert_eq!(
            APPLIED_3D.load(Ordering::SeqCst),
            0,
            "a refused renderer applies no settings"
        );

        assert_eq!(apply("type = \"acacia.render.renderer3d\"\n"), StatusCode::Ok);
        assert_eq!(
            (APPLIED_3D.load(Ordering::SeqCst), APPLIED_2D.load(Ordering::SeqCst)),
            (1, 1)
        );
    })
    .expect("no world is bound");
}

#[test]
fn forward_renderer_applied_through_assembly_shapes_out_deferred_features() {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    let mut registry = RenderFeatureConstructorRegistry::new();
    registry.register(
        RenderFeatureDescriptor::new("acacia::gbuffer", "GBufferAsset")
            .with_event(RenderPassEvent::GBuffer)
            .with_rendering_paths(RenderingPaths::only(RenderingPath::Deferred)),
        |_| Ok(Box::new(DeferredOnlyFeature("acacia::gbuffer"))),
    );
    world.insert_resource(registry);

    enter_world(&mut world, |_| {
        let status = apply(
            "type = \"acacia.render.renderer3d\"\nrendering_path = 1\n\
             [[features]]\nid = \"acacia::gbuffer\"\nenabled = true\n",
        );
        assert_eq!(status, StatusCode::Ok);
    })
    .expect("no world is bound");

    let info = world.resource::<AcaciaRenderer>().feature_info();
    assert_eq!(info.len(), 1);
    assert!(!info[0].enabled);
    assert!(world.resource::<CameraRenderers>().is_assembled());
}
