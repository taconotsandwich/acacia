use acacia_app::App;
use acacia_render::config::assemble_default_renderers;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render::{AcaciaRenderer, CameraRenderers, CameraSourceKind, FRAME_TARGET_GRAPH_OUTPUT, RenderPassEvent};

use crate::{LIGHT2D_FEATURE_ID, LightPlugin2D};

struct PostStub {
    id: &'static str,
    event: RenderPassEvent,
    order: i32,
}

impl AcaciaRenderFeature for PostStub {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        self.id
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(self.event)
    }

    fn order(&self) -> i32 {
        self.order
    }

    fn add_passes(&self, _graph: &mut acacia_render::RenderGraph, _ctx: &acacia_render::RenderGraphContext<'_>) {}
}

impl acacia_render::engine::NativeRenderFeature for PostStub {}

fn tonemap() -> Box<dyn acacia_render::engine::NativeRenderFeature> {
    Box::new(PostStub {
        id: "acacia::tonemap",
        event: RenderPassEvent::PostProcessing,
        order: 500,
    })
}

fn composite() -> Box<dyn acacia_render::engine::NativeRenderFeature> {
    Box::new(PostStub {
        id: "acacia::composite",
        event: RenderPassEvent::Composite,
        order: 0,
    })
}

fn light2d_produces(pipeline: &AcaciaRenderer) -> Vec<PipelineSlot> {
    pipeline
        .feature_info()
        .into_iter()
        .find(|feature| feature.id == LIGHT2D_FEATURE_ID)
        .expect("acacia::light2d must be registered")
        .produces
}

#[test]
fn light2d_target_reconciles_to_ldr_at_assembly_regardless_of_plugin_order() {
    let build = |light_first: bool| {
        let mut app = App::new();
        app.add_resource(AcaciaRenderer::new());
        if light_first {
            app.add_plugin(LightPlugin2D);
            let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
            pipeline.add_feature(tonemap());
            pipeline.add_feature(composite());
        } else {
            let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
            pipeline.add_feature(tonemap());
            pipeline.add_feature(composite());
            app.add_plugin(LightPlugin2D);
        }
        assemble_default_renderers(&mut app.world).unwrap();
        app
    };

    let light_first = build(true);
    let post_first = build(false);

    assert_eq!(
        light2d_produces(&light_first.world.resource::<AcaciaRenderer>()),
        vec![PipelineSlot::Color("ldr".to_owned())]
    );
    assert_eq!(
        light2d_produces(&light_first.world.resource::<AcaciaRenderer>()),
        light2d_produces(&post_first.world.resource::<AcaciaRenderer>())
    );
}

#[test]
fn light2d_populates_camera2d_kind_renderer_in_either_registration_order() {
    let build = |light_first: bool| {
        let mut app = App::new();
        app.add_resource(AcaciaRenderer::new());
        if light_first {
            app.add_plugin(LightPlugin2D);
            app.world
                .resource_mut::<CameraRenderers>()
                .insert_kind(CameraSourceKind::Camera2D, AcaciaRenderer::new());
        } else {
            let mut renderers = CameraRenderers::default();
            renderers.insert_kind(CameraSourceKind::Camera2D, AcaciaRenderer::new());
            app.add_resource(renderers);
            app.add_plugin(LightPlugin2D);
        }
        assemble_default_renderers(&mut app.world).unwrap();
        app
    };

    let light_first = build(true);
    let kind_first = build(false);

    let first_renderers = light_first.world.resource::<CameraRenderers>();
    let first_kind = first_renderers.kind_renderer(CameraSourceKind::Camera2D).unwrap();
    let second_renderers = kind_first.world.resource::<CameraRenderers>();
    let second_kind = second_renderers.kind_renderer(CameraSourceKind::Camera2D).unwrap();
    assert_eq!(
        light2d_produces(first_kind),
        vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.to_owned())]
    );
    assert_eq!(light2d_produces(first_kind), light2d_produces(second_kind));
}

#[test]
fn light2d_plugin_prepares_cookies_in_every_render_frame() {
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};

    let mut app = App::new();
    app.add_plugins(acacia_app::DefaultPlugins);
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(LightPlugin2D);
    let stale = texture_ref_from_parts(TextureRefParts::RuntimeTexture(1));
    app.world
        .resource_mut::<crate::LightCookies2D>()
        .resolved
        .insert(stale, Ok([0.0, 0.0, 0.5, 0.5]));

    app.update();
    assert!(
        app.world.resource::<crate::LightCookies2D>().resolved.is_empty(),
        "a frame without a cookie light clears what the last one resolved"
    );
}
