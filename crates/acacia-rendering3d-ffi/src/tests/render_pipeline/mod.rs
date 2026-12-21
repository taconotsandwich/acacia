use acacia_ecs::World;
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::{AcaciaRenderFeature, AcaciaRenderer, RenderPassEvent};
use acacia_rendering_ffi::render_pipeline::{
    acacia_render_pipeline_apply_config, acacia_renderer_get_feature_count, acacia_renderer_get_feature_enabled,
    acacia_renderer_get_feature_id, acacia_renderer_get_feature_name, acacia_renderer_set_feature_enabled,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

/// A stand-in for the plugin feature `id`, drawing where that feature does.
struct TestFeature {
    id: &'static str,
    display_name: &'static str,
}

impl AcaciaRenderFeature for TestFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &str {
        self.display_name
    }
    fn event(&self) -> Option<RenderPassEvent> {
        Some(plugin_place(self.id).0)
    }
    fn order(&self) -> i32 {
        plugin_place(self.id).1
    }
    fn add_passes(&self, _graph: &mut acacia_render::RenderGraph, _ctx: &acacia_render::RenderGraphContext<'_>) {}
}

impl acacia_render::engine::NativeRenderFeature for TestFeature {}

/// Where the plugin feature `id` draws. `acacia::unlit_gpu_cull` stands for
/// a pass a plugin draws just before the forward opaque pass.
fn plugin_place(id: &str) -> (RenderPassEvent, i32) {
    match id {
        "acacia::skinned_mesh_deform" => (RenderPassEvent::BeforeRendering, 0),
        "acacia::shadow" => (RenderPassEvent::Shadows, 0),
        "acacia::light_clusters" => (RenderPassEvent::PrePasses, 100),
        "acacia::gbuffer" => (RenderPassEvent::GBuffer, 0),
        "acacia::depth_normal_prepass" => (RenderPassEvent::GBuffer, 400),
        "acacia::terrain_gbuffer" => (RenderPassEvent::GBuffer, 500),
        "acacia::deferred_lighting" => (RenderPassEvent::DeferredLights, 0),
        "acacia::unlit_gpu_cull" => (RenderPassEvent::Opaques, -100),
        "acacia::opaque" => (RenderPassEvent::Opaques, 0),
        "acacia::forward_opaque_pbr" => (RenderPassEvent::Opaques, 100),
        "acacia::object_motion" => (RenderPassEvent::AfterOpaques, 0),
        "acacia::sky" => (RenderPassEvent::Skybox, 0),
        "acacia::scene_color_copy" => (RenderPassEvent::Transparents, 0),
        "acacia::forward_transmissive" => (RenderPassEvent::Transparents, 100),
        "acacia::transparent" => (RenderPassEvent::Transparents, 300),
        "acacia::world_sprites" => (RenderPassEvent::AfterTransparents, 100),
        "acacia::exposure" => (RenderPassEvent::AfterTransparents, 300),
        "acacia::immediate_depth" => (RenderPassEvent::AfterTransparents, 400),
        "acacia::temporal_anti_aliasing" => (RenderPassEvent::PostProcessing, 0),
        "acacia::tonemap" => (RenderPassEvent::PostProcessing, 500),
        "acacia::composite" => (RenderPassEvent::Composite, 0),
        "acacia::immediate_overlay" => (RenderPassEvent::AfterComposite, 100),
        "acacia::terrain_debug_lod" => (RenderPassEvent::AfterComposite, 200),
        other => panic!("no stand-in place for {other}"),
    }
}

/// Populate a constructor registry from the render packages compiled into this
/// build, matching the boot path: the full-replace FFI can only construct
/// features whose package plugin registered a constructor.
fn populated_registry() -> RenderFeatureConstructorRegistry {
    crate::register();
    let mut registry = RenderFeatureConstructorRegistry::new();
    acacia_material::register_authored_feature_constructors(&mut registry);
    acacia_post::register_authored_feature_constructors(&mut registry);
    registry
}

fn setup_empty() -> World {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    world.insert_resource(populated_registry());
    world
}

fn setup_populated() -> World {
    let mut world = World::new();
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::opaque",
        display_name: "Opaque Pass",
    }));
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::tonemap",
        display_name: "Tonemapping",
    }));
    world.insert_resource(pipeline);
    world.insert_resource(populated_registry());
    world
}

fn feature_count() -> i32 {
    // SAFETY: null renderer id addresses the default 3D renderer.
    unsafe { acacia_renderer_get_feature_count(0, std::ptr::null()) }
}

fn feature_enabled(index: i32) -> u8 {
    // SAFETY: null renderer id addresses the default 3D renderer.
    unsafe { acacia_renderer_get_feature_enabled(0, std::ptr::null(), index) }
}

fn feature_id(index: i32) -> String {
    let mut buf = [0u8; 128];
    // SAFETY: null renderer id addresses the default 3D renderer; `buf` is `buf.len()` writable bytes.
    let len = unsafe { acacia_renderer_get_feature_id(0, std::ptr::null(), index, buf.as_mut_ptr(), buf.len() as i32) };
    assert!(len > 0);
    std::str::from_utf8(&buf[..len as usize]).unwrap().to_string()
}

/// Bake a readable authoring fixture and apply it through the binary-only FFI.
fn apply_config(source: &[u8]) -> StatusCode {
    let source = std::str::from_utf8(source).expect("test config must be UTF-8");
    let value: acacia_binary::Value = toml::from_str(source).expect("test config must parse");
    apply_binary_config(&acacia_binary::binary_value::encode(&value).unwrap())
}

fn apply_binary_config(payload: &[u8]) -> StatusCode {
    // SAFETY: `payload` is `payload.len()` readable bytes.
    unsafe { acacia_render_pipeline_apply_config(payload.as_ptr(), payload.len() as i32) }
}

include!("basic.rs");
include!("configuration.rs");
include!("rendering_path.rs");
include!("carried_features.rs");
include!("arguments.rs");
