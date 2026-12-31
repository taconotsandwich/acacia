use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::test_helpers::try_init_gpu;
use acacia_gpu::{GpuBindGroupId, GpuBufferId, GpuDevice, GpuTextureId};
use acacia_material::opaque_batches::builder::{OpaqueSourceEntry, build_opaque_batch_plan};
use acacia_material::opaque_batches::{AcaciaOpaqueCompactionFeature, AlphaVariant, BatchPipelineSpec, OpaqueBucket};
use acacia_render::engine::RhiRenderGraph;
use acacia_render3d::gpu_cull::AcaciaGpuCullFeature;
use acacia_render3d::{InstanceBuffer, InstanceData, InstanceTable};
use acacia_rhi::TextureFormat;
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

/// A world with the cull + opaque compaction shaders, two instances, and a batch plan.
fn cull_world(gpu: &GpuDevice, frames: &mut Frames) -> World {
    let shaders = build_shader_library(
        &[
            ("acacia-render3d", acacia_render3d::shader_registry::VARIANT_SETS),
            ("acacia-material", acacia_material::SHADER_VARIANT_SETS),
        ],
        &[shader_backend(gpu)],
    )
    .expect("compile the cull and compaction shaders");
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
    let mut table = InstanceTable::new();
    let mut uploads = acacia_gpu::FrameUploadBatch::new();
    let layout = acacia_render3d::create_instance_table_layout(gpu, &mut frames.bind_groups);
    table
        .initialize_gpu(gpu, &mut frames.buffers, &mut frames.bind_groups, layout)
        .expect("init instance table");
    let mut sources = Vec::new();
    for i in 0..INSTANCES as u32 {
        let slot = table.allocate_range(1).first;
        sources.push(OpaqueSourceEntry {
            bucket: OpaqueBucket::Unlit,
            pipeline: BatchPipelineSpec::Unlit {
                alpha: AlphaVariant::Opaque,
                double_sided: false,
                shader: acacia_material::DrawShader::Builtin,
            },
            deformed: false,
            material_bind_group: GpuBindGroupId::PLACEHOLDER,
            mesh_kind: 0,
            vertex_buffer: GpuBufferId::PLACEHOLDER,
            index_buffer: GpuBufferId::PLACEHOLDER,
            first_index: 0,
            base_vertex: 0,
            index_count: 3,
            table_slot: slot,
            instance_count: 1,
            visibility_index: i,
            gi_override: 0,
        });
    }
    let _ = table.upload(gpu, &mut frames.buffers, &mut uploads, &mut frames.bind_groups);
    let _ = uploads.submit(gpu);
    world.insert_resource(table);
    world.insert_resource(build_opaque_batch_plan(sources, vec![0b11], true, 256));
    world
}

/// One frame: the cull/compaction `feature` builds, and a pass reads what it produces.
fn draw(
    gpu: &GpuDevice,
    frames: &mut Frames,
    world: &World,
    feature: &dyn acacia_render::engine::NativeRenderFeature,
    outputs: (&str, &str),
    target: GpuTextureId,
) {
    let mut graph = RhiRenderGraph::new(SIZE, SIZE);
    acacia_render::engine::run_feature_passes(feature, &mut graph, world);
    graph.import_texture("target", target);
    graph.add_pass("culled_draw", |pass| {
        pass.read_buffer(outputs.0);
        pass.read_buffer(outputs.1);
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
    let mut frames = Frames::default();
    let world = cull_world(&gpu, &mut frames);
    struct FeatureCase {
        name: &'static str,
        feature: Box<dyn acacia_render::engine::NativeRenderFeature>,
        outputs: (&'static str, &'static str),
        want: (u64, u64),
    }
    let features = [
        FeatureCase {
            name: "kept",
            feature: Box::new(AcaciaGpuCullFeature {
                max_instances: 64,
                hiz_enabled: false,
                ..Default::default()
            }),
            outputs: ("indirect_args", "visible_instances"),
            want: (2, 20 + (INSTANCES * size_of::<InstanceData>()) as u64),
        },
        FeatureCase {
            name: "opaque_compaction",
            feature: Box::new(AcaciaOpaqueCompactionFeature::new()),
            outputs: ("opaque_indirect_args", "opaque_compacted_instances"),
            want: (0, 0),
        },
    ];
    let target = frames.target(&gpu, SIZE, TextureFormat::Rgba8Unorm);
    for case in &features {
        let written = frame_writes(&gpu, FRAMES, || {
            draw(&gpu, &mut frames, &world, case.feature.as_ref(), case.outputs, target);
        });
        for (index, frame) in written.iter().enumerate().skip(STILL_FROM) {
            assert_eq!(frame.total(), case.want, "{} frame {index}: {written:?}", case.name);
        }
    }
}
