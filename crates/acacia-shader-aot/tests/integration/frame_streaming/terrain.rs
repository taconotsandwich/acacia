use acacia_app::FrameExecution;
use acacia_gpu::test_helpers::try_init_gpu;
use acacia_gpu::GpuDevice;
use acacia_material::PbrMaterial;
use acacia_terrain::TerrainRenderPlugin3D;

use super::{counting_device, frame_writes, BufferWrites};
use crate::mixed_camera_jobs::terrain::TERRAIN;
use crate::mixed_camera_jobs::{world_space_app, Extra};

const FRAMES: usize = 8;
/// Frames before this one may still upload the terrain, or make the copies
/// they write into: a backend that does not report when the GPU is done with
/// a buffer makes every copy before it reuses one.
const STILL_FROM: usize = 4;

/// Nothing: the app without the terrain renderer.
const NO_TERRAIN: Extra = Extra {
    registries: &[],
    setup: |_| {},
};

/// The terrain renderer with nothing to draw.
const TERRAIN_RENDERER: Extra = Extra {
    registries: TERRAIN.registries,
    setup: |app| {
        app.add_plugin(TerrainRenderPlugin3D);
    },
};

/// The writes of the still frames of a deferred world space app with what
/// `extra` adds.
fn still_frame_writes(gpu: &GpuDevice, extra: Extra) -> Vec<BufferWrites> {
    let (mut app, _, _, _) = world_space_app(gpu, 1, PbrMaterial::default(), extra);
    let written = frame_writes(gpu, FRAMES, || {
        app.run_frame(FrameExecution::UpdateAndRender);
    });
    written[STILL_FROM..].to_vec()
}

#[test]
fn still_frames_write_no_terrain_view() {
    if try_init_gpu().is_none() {
        return;
    }
    let gpu = counting_device();
    let bare = still_frame_writes(&gpu, NO_TERRAIN);
    let renderer = still_frame_writes(&gpu, TERRAIN_RENDERER);
    // A still camera finds the view the renderer streamed the frame before
    // in place.
    assert_eq!(renderer, bare);
}

#[test]
fn still_frames_write_no_terrain_uniforms() {
    if try_init_gpu().is_none() {
        return;
    }
    let gpu = counting_device();
    let renderer = still_frame_writes(&gpu, TERRAIN_RENDERER);
    let terrain = still_frame_writes(&gpu, TERRAIN);
    // Each still frame draws the terrain into the G-buffer from where the
    // frame before drew it, so it writes no more than the renderer alone.
    assert_eq!(terrain, renderer);
}
