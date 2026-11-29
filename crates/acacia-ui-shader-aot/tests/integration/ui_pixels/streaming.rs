use acacia_ecs::World;
use acacia_gpu::test_helpers::{gpu_test_graphics_config, try_init_gpu, validate_gpu_test_adapter};
use acacia_gpu::{BackendId, GpuDevice, PipelineCache, TextureFormat, TextureHandle};
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;
use acacia_ui_paint::{ClipId, ClipShape, UiColorMatrix, UiDrawList, UiEffect};

use super::{CanvasMode, SIZE, assert_pixel, configured_world, modes, render, scene};

const FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;
const FRAMES: usize = 12;

/// Counters belong to a device, and the shared test device also counts the
/// writes of every test running beside this one.
fn counting_device() -> Option<GpuDevice> {
    try_init_gpu()?;
    let device = GpuDevice::new_with_config(&gpu_test_graphics_config())
        .and_then(validate_gpu_test_adapter)
        .expect("the test adapter opens a second device");
    Some(device)
}

/// Frame `index` of a scene that changes every frame: a rect whose colour
/// moves, cut by a mask whose shape moves, inside an isolated layer. Every
/// frame then writes instances, clip shapes, and view and composite uniforms.
fn frame(index: usize) -> UiDrawList {
    let mut list = scene(&[vec![UiEffect::ColorMatrix(UiColorMatrix::opacity(0.5))]]);
    let clip = list.clips.push_shape(
        ClipId::ROOT,
        ClipShape::Ellipse {
            center: [28.0; 2],
            radii: [8.0 + (index % 4) as f32; 2],
        },
    );
    list.batches[0].clip = clip;
    list.rect_instances[0].color = [1.0, index as f32 / FRAMES as f32, 0.0, 1.0];
    list
}

/// The render state frames share, as an app keeps it between frames.
#[derive(Default)]
struct Frames {
    textures: acacia_gpu::TextureStore,
    buffers: acacia_gpu::BufferStore,
    pool: acacia_gpu::TexturePool,
    buffer_pool: acacia_gpu::BufferPool,
    pipelines: acacia_gpu::PipelineCache,
    bind_groups: acacia_gpu::BindGroupStore,
    samplers: acacia_gpu::SamplerCache,
}

impl Frames {
    /// Submits one frame into a target of its own without waiting for it.
    fn draw(
        &mut self,
        gpu: &GpuDevice,
        world: &World,
        feature: &dyn RenderFeature,
    ) -> TextureHandle {
        let output = self.textures.create(
            gpu,
            &acacia_gpu::TextureDescriptor {
                label: "ui_streaming_output",
                size: acacia_gpu::Extent3d {
                    width: SIZE,
                    height: SIZE,
                    depth_or_array_layers: 1,
                },
                format: FORMAT,
                usage: acacia_gpu::TextureUsages::RENDER_ATTACHMENT
                    | acacia_gpu::TextureUsages::COPY_SRC
                    | acacia_gpu::TextureUsages::TEXTURE_BINDING,
                mip_level_count: 1,
                sample_count: 1,
                dimension: acacia_gpu::TextureDimension::D2,
            },
        );
        let mut graph = RenderGraph::new(SIZE, SIZE);
        graph.import_texture("ldr", output);
        graph.import_texture(
            "depth",
            modes::scene_depth(gpu, &mut self.textures, [SIZE; 2]),
        );
        graph.add_pass("scene", |pass| {
            pass.write_color("ldr", FORMAT);
            pass.read_depth("depth");
        });
        feature.build(&mut graph, world);
        graph.set_output("ldr");
        graph
            .execute_with_world(
                gpu,
                &mut self.pool,
                &mut self.buffer_pool,
                &mut self.textures,
                &mut self.buffers,
                &self.pipelines,
                &self.bind_groups,
                &self.samplers,
                world,
            )
            .expect("execute production UI passes");
        output
    }
}

#[test]
fn cold_ui_preparation_finishes_before_the_first_nonblocking_frame() {
    let Some(gpu) = counting_device() else {
        return;
    };
    let gpu = gpu.with_pipeline_waiting(false);
    let cache = gpu.pipeline_cache();
    let _recording = PipelineCache::rendering();
    let (mut world, feature) =
        configured_world(&gpu, scene(&[]), FORMAT, CanvasMode::Overlay, |_| {});
    assert!(
        world
            .get_resource::<acacia_ui_paint::UiPipelines>()
            .is_some()
    );
    let prepared = cache.statistics();
    assert!(prepared.render_builds > 0, "{prepared:?}");
    assert!(prepared.draw_misses > 0, "{prepared:?}");
    assert_eq!(prepared.pending_lookups, 0, "{prepared:?}");

    acacia_ui_paint::ui_gpu_upload_system(&mut world);
    let reused = cache.statistics();
    assert_eq!(reused.render_builds, prepared.render_builds);
    assert_eq!(reused.hits, prepared.hits);
    assert_eq!(reused.pending_lookups, 0);

    let mut frames = Frames::default();
    let output = frames.draw(&gpu, &world, feature.as_ref());
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        frames.textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ));
    assert_pixel(&pixels, [28, 28], [255, 0, 0, 255], 1);
}

#[test]
fn frames_the_gpu_still_draws_leave_the_next_frame_writing_in_place() {
    let Some(gpu) = counting_device() else {
        return;
    };
    let (mut world, feature) =
        configured_world(&gpu, frame(0), FORMAT, CanvasMode::Overlay, |_| {});
    let mut frames = Frames::default();
    let before = gpu.transfer_statistics();
    let mut output = None;
    for index in 0..FRAMES {
        world.insert_resource(frame(index));
        acacia_ui_paint::ui_gpu_upload_system(&mut world);
        output = Some(frames.draw(&gpu, &world, feature.as_ref()));
        // Two frames at a time, so the GPU may still draw one while the CPU
        // writes the next.
        if index % 2 == 1 {
            gpu.poll_wait().unwrap();
        }
    }
    let counted = gpu.transfer_statistics().since(before);
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        frames.textures.texture(output.unwrap()).unwrap(),
        SIZE,
        SIZE,
    ));

    // The last frame draws what the same scene drawn on its own does.
    assert_eq!(pixels, render(&gpu, frame(FRAMES - 1), FORMAT));
    // wgpu does not report when the GPU is done with a buffer, so its writes
    // always queue behind the frames before.
    if gpu.backend().id != BackendId::WGPU {
        assert!(counted.direct_buffer_writes > 0, "{counted:?}");
        assert_eq!(counted.staged_buffer_writes, 0, "{counted:?}");
    }
}
