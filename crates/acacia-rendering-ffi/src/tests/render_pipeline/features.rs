use acacia_ecs::World;
use acacia_render::{AcaciaRenderFeature, RenderGraph, AcaciaRenderPipeline};
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;

struct NamedFeature;

impl AcaciaRenderFeature for NamedFeature {
    fn id(&self) -> &'static str {
        "test::feature"
    }

    fn name(&self) -> &str {
        "Test Feature"
    }

    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
}

#[test]
fn get_feature_id_checks_bounds_and_copies_valid_feature() {
    let mut world = World::new();
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(Box::new(NamedFeature));
    world.insert_resource(pipeline);

    enter_world(&mut world, |_| {
        assert_eq!(acacia_render_pipeline_get_feature_count(), 1);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 1);

        let mut buf = [0_u8; 32];
        // SAFETY: `buf` is 32 writable bytes.
        let len = unsafe { acacia_render_pipeline_get_feature_id(0, buf.as_mut_ptr(), 32) };
        assert_eq!(len, "test::feature".len() as i32);
        assert_eq!(&buf[..len as usize], b"test::feature");

        // SAFETY: `buf` is 32 writable bytes; out-of-range index returns 0 without writing.
        let oob = unsafe { acacia_render_pipeline_get_feature_id(1, buf.as_mut_ptr(), 32) };
        assert_eq!(oob, 0);
        // SAFETY: `buf` is 32 writable bytes; negative index returns 0.
        let neg = unsafe { acacia_render_pipeline_get_feature_id(-1, buf.as_mut_ptr(), 32) };
        assert_eq!(neg, 0);
    })
    .expect("no world is bound");
}
