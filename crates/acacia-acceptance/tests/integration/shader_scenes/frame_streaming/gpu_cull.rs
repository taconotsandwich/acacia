use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::test_helpers::try_init_gpu;
use acacia_gpu::{GpuDevice, TextureFormat, TextureHandle};
use acacia_material::{
    LitGpuCullFeature, LitGpuDrivenState, UnlitGpuCullFeature, UnlitGpuDrivenState,
};
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;
use acacia_render3d::gpu_cull::{GpuCullFeature, MultiBatchCull};
use acacia_render3d::{InstanceBuffer, InstanceData};
use acacia_shader::ShaderVariantCache;
use acacia_shader_aot::build_shader_library;
use bytemuck::Zeroable;

use super::{Frames, counting_device, frame_writes};
use acacia_shader_test_support::shader_backend;

const SIZE: u32 = 16;
const FRAMES: usize = 8;
/// Frames before this one may still make the copies they write into: a
/// backend that does not report when the GPU is done with a buffer makes
/// every copy before it reuses one.
const STILL_FROM: usize = 4;
const INSTANCES: usize = 2;
/// The one batch of the multi-batch culls.
const ONE_BATCH: MultiBatchCull = MultiBatchCull {
    batch_count: 1,
    max_per_batch: 64,
};

/// A world with the cull shader, two instances, and the state the GPU-driven
/// unlit and lit paths hand their culls.
fn cull_world(gpu: &GpuDevice) -> World {
    let shaders = build_shader_library(
        &[(
            "acacia-render3d",
            acacia_render3d::shader_registry::VARIANT_SETS,
        )],
        &[shader_backend(gpu)],
    )
    .expect("compile the cull shader");
    let mut world = World::new();
    world.insert_resource(ShaderVariantCache::new(Arc::new(shaders)));
    let mut instances = InstanceBuffer::with_capacity(INSTANCES as u32);
    for _ in 0..INSTANCES {
        instances.push(InstanceData {
            model_matrix: glam::Mat4::IDENTITY.to_cols_array_2d(),
            previous_model_matrix: glam::Mat4::IDENTITY.to_cols_array_2d(),
            bounds_radius: 1.0,
            ..InstanceData::zeroed()
        });
    }
    world.insert_resource(instances);
    world.insert_resource(UnlitGpuDrivenState {
        cull: ONE_BATCH,
        max_instances: 64,
    });
    world.insert_resource(LitGpuDrivenState {
        cull: ONE_BATCH,
        max_instances: 64,
    });
    world
}

/// One frame: the cull `feature` builds, and a pass reads what it produces.
fn draw(
    gpu: &GpuDevice,
    frames: &mut Frames,
    world: &World,
    feature: &dyn RenderFeature,
    target: TextureHandle,
) {
    let mut graph = RenderGraph::new(SIZE, SIZE);
    feature.build(&mut graph, world);
    graph.import_texture("target", target);
    graph.add_pass("culled_draw", |pass| {
        pass.read_buffer("indirect_args");
        pass.read_buffer("visible_instances");
        pass.write_color("target", TextureFormat::Rgba8Unorm);
    });
    graph.set_output("target");
    frames.execute(gpu, &mut graph, world);
}

#[test]
fn still_frames_write_no_cull_parameters() {
    if try_init_gpu().is_none() {
        return;
    }
    let gpu = counting_device();
    let world = cull_world(&gpu);
    // A cull kept across frames, and the GPU-driven paths' culls, which
    // configure a cull of their own each frame.
    let features: [(&str, Box<dyn RenderFeature>); 3] = [
        (
            "kept",
            Box::new(GpuCullFeature {
                max_instances: 64,
                hiz_enabled: false,
                ..Default::default()
            }),
        ),
        ("unlit", Box::new(UnlitGpuCullFeature::default())),
        ("lit", Box::new(LitGpuCullFeature::default())),
    ];
    let mut frames = Frames::default();
    let target = frames.target(&gpu, SIZE, TextureFormat::Rgba8Unorm);
    for (name, feature) in &features {
        let written = frame_writes(&gpu, FRAMES, || {
            draw(&gpu, &mut frames, &world, feature.as_ref(), target);
        });
        // Each frame resets the one record of indirect arguments and uploads
        // the instances; the parameters do not change, so they are not
        // written again.
        let want = (2, 20 + (INSTANCES * size_of::<InstanceData>()) as u64);
        for (index, frame) in written.iter().enumerate().skip(STILL_FROM) {
            assert_eq!(frame.total(), want, "{name} frame {index}: {written:?}");
        }
    }
}
