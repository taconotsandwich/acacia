//! Still scenes reuse their object and light data. Temporal camera uniforms
//! still advance each frame, independently of that scene data.

use acacia_ecs::World;
use acacia_gpu::test_helpers::{gpu_test_graphics_config, validate_gpu_test_adapter};
use acacia_gpu::{GpuDevice, GraphicsConfig, TextureFormat, TextureHandle};
use acacia_render::graph::RenderGraph;

#[cfg(feature = "acacia-rendering3d")]
mod gpu_cull;
#[cfg(all(feature = "acacia-rendering3d", feature = "acacia-tilemap"))]
mod immediate;
#[cfg(all(
    feature = "acacia-lighting2d",
    feature = "acacia-rendering3d",
    feature = "acacia-tilemap"
))]
mod light2d;
#[cfg(all(feature = "acacia-rendering3d", feature = "acacia-tilemap"))]
mod line;
#[cfg(all(feature = "acacia-rendering3d", feature = "acacia-tilemap"))]
mod material;
#[cfg(feature = "acacia-rendering3d")]
mod post;
#[cfg(all(feature = "acacia-terrain3d", feature = "acacia-tilemap"))]
mod terrain;
#[cfg(all(feature = "acacia-particles3d", feature = "acacia-tilemap"))]
mod vfx;

/// A device of the test's own, once the test adapter is known to open:
/// counters belong to a device, and the shared test device also counts the
/// writes of every test running beside this one.
fn counting_device() -> GpuDevice {
    counting_device_with(gpu_test_graphics_config())
}

/// A [`counting_device`] opened with `config`.
fn counting_device_with(config: GraphicsConfig) -> GpuDevice {
    GpuDevice::new_with_config(&config)
        .and_then(validate_gpu_test_adapter)
        .expect("the test adapter opens a second device")
        // Finish lazy pipelines and their first-use uploads in the warm-up frames.
        .with_pipeline_waiting(true)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct BufferWrites {
    direct: (u64, u64),
    staged: (u64, u64),
}

impl BufferWrites {
    fn total(self) -> (u64, u64) {
        (self.direct.0 + self.staged.0, self.direct.1 + self.staged.1)
    }
}

/// The buffer writes, and the bytes they write, of each of `count` frames
/// `draw` records. Each frame waits for the GPU before the next one starts, so
/// which copies a frame finds busy does not hang on how fast the GPU draws;
/// frames in flight are the streamed buffers' own tests.
fn frame_writes(gpu: &GpuDevice, count: usize, mut draw: impl FnMut()) -> Vec<BufferWrites> {
    (0..count)
        .map(|_| {
            let before = gpu.transfer_statistics();
            draw();
            let counted = gpu.transfer_statistics().since(before);
            assert_eq!(
                gpu.pipeline_cache().statistics().pending_lookups,
                0,
                "counted frames must wait for pipeline initialization"
            );
            gpu.poll_wait().expect("wait for the frame");
            BufferWrites {
                direct: (counted.direct_buffer_writes, counted.direct_buffer_bytes),
                staged: (counted.staged_buffer_writes, counted.staged_buffer_bytes),
            }
        })
        .collect()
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
    /// A `size` square target the frames draw into.
    fn target(&mut self, gpu: &GpuDevice, size: u32, format: TextureFormat) -> TextureHandle {
        self.textures.create(
            gpu,
            &acacia_gpu::TextureDescriptor {
                label: "frame_streaming_target",
                size: acacia_gpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
                format,
                usage: acacia_gpu::TextureUsages::RENDER_ATTACHMENT
                    | acacia_gpu::TextureUsages::TEXTURE_BINDING,
                mip_level_count: 1,
                sample_count: 1,
                dimension: acacia_gpu::TextureDimension::D2,
            },
        )
    }

    /// Submits `graph` without waiting for it.
    fn execute(&mut self, gpu: &GpuDevice, graph: &mut RenderGraph, world: &World) {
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
            .expect("execute the frame");
    }
}
