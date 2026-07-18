use acacia_material::SkyboxCubemapConfig;
#[cfg(all(feature = "acacia-render2d", feature = "acacia-ui"))]
use acacia_render::feature::PipelineSlot;
use acacia_render::shadow::{ShadowConfig, ShadowQuality};
use acacia_render::RenderTargetSettings;
use acacia_render::{RenderFeature, RenderGraph, RenderPipeline};

use super::*;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::StatusCode;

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

fn setup_empty() -> World {
    clear_world_ptr();
    let mut world = World::new();
    world.insert_resource(RenderPipeline::new());
    world
}

fn setup_populated() -> World {
    clear_world_ptr();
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
    world
}

fn feature_id(index: i32) -> String {
    let mut buf = [0u8; 128];
    let len =
        unsafe { acacia_render_pipeline_get_feature_id(index, buf.as_mut_ptr(), buf.len() as i32) };
    assert!(len > 0);
    std::str::from_utf8(&buf[..len as usize])
        .unwrap()
        .to_string()
}

include!("tests/basic.rs");
include!("tests/configuration.rs");
include!("tests/additive.rs");
