use acacia_light3d::shadow::{ShadowConfig, ShadowQuality};
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::{RenderFeature, RenderGraph, RenderPipeline};

use super::*;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

struct TestFeature {
    id: &'static str,
    display_name: &'static str,
}

impl RenderFeature for TestFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &str {
        self.display_name
    }
    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
}

/// Populate a constructor registry from the render packages compiled into this
/// build, matching the boot path: the full-replace FFI can only construct
/// features whose package plugin registered a constructor.
fn populated_registry() -> RenderFeatureConstructorRegistry {
    let mut registry = RenderFeatureConstructorRegistry::new();
    acacia_material::register_authored_feature_constructors(&mut registry);
    acacia_post::register_authored_feature_constructors(&mut registry);
    #[cfg(feature = "acacia-ui")]
    acacia_ui_paint::register_authored_feature_constructors(&mut registry);
    #[cfg(feature = "acacia-rendering2d")]
    acacia_render2d::render_plugin::register_authored_feature_constructors(&mut registry);
    registry
}

fn setup_empty() -> World {
    let mut world = World::new();
    world.insert_resource(RenderPipeline::new());
    world.insert_resource(populated_registry());
    world
}

fn setup_populated() -> World {
    let mut world = World::new();
    let mut pipeline = RenderPipeline::new();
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

fn feature_id(index: i32) -> String {
    let mut buf = [0u8; 128];
    // SAFETY: `buf` is `buf.len()` writable bytes.
    let len =
        unsafe { acacia_render_pipeline_get_feature_id(index, buf.as_mut_ptr(), buf.len() as i32) };
    assert!(len > 0);
    std::str::from_utf8(&buf[..len as usize])
        .unwrap()
        .to_string()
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
