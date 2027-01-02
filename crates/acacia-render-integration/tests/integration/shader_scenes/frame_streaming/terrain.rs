use acacia_app::FrameExecution;
use acacia_core::Vector3;
use acacia_gpu::GpuDevice;
use acacia_gpu::test_helpers::try_init_gpu;
use acacia_material::PbrMaterial;
use acacia_terrain::TerrainRenderPlugin3D;

use super::{BufferWrites, counting_device, frame_writes};
use crate::shader_scenes::mixed_camera_jobs::terrain::TERRAIN;
use crate::shader_scenes::mixed_camera_jobs::{Extra, world_space_app};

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
fn still_frame_writes(gpu: &GpuDevice, extra: Extra, local_shadow: bool) -> Vec<BufferWrites> {
    let (mut app, _, _, _) = world_space_app(gpu, 1, PbrMaterial::default(), extra);
    if local_shadow {
        let config = acacia_render::config::AcaciaRendererConfig {
            asset_type: Some("acacia.render.renderer3d".into()),
            rendering_path: Some(acacia_render::engine::rendering_path_authored(
                acacia_render::RenderingPath::Forward,
            )),
            settings: Default::default(),
            features: Vec::new(),
            drawn_pass_tags: Vec::new(),
        };
        acacia_render::config::apply_authored_pipeline(&mut app.world, &config).unwrap();
        let light = app.world.spawn();
        app.world.add_component(
            light,
            acacia_light3d::PointLight3D::default()
                .with_intensity(80000.0)
                .unwrap()
                .with_range(1000.0)
                .unwrap()
                .with_casts_shadows(true),
        );
        app.world.add_component(
            light,
            acacia_ecs::Transform3D::identity()
                .with_local_position(Vector3::new(0.0, 200.0, 0.0))
                .to_world(),
        );
    }
    let written = frame_writes(gpu, FRAMES, || {
        app.run_frame(FrameExecution::UpdateAndRender);
    });
    if local_shadow {
        assert_eq!(
            app.world.resource::<acacia_light3d::ShadowState>().local_shadows.len(),
            6,
            "the actual local shadow views must be prepared every measured frame"
        );
    }
    written[STILL_FROM..].to_vec()
}

#[test]
fn still_frames_write_no_terrain_view() {
    if try_init_gpu().is_none() {
        return;
    }
    let gpu = counting_device();
    let bare = still_frame_writes(&gpu, NO_TERRAIN, false);
    let renderer = still_frame_writes(&gpu, TERRAIN_RENDERER, false);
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
    let renderer = still_frame_writes(&gpu, TERRAIN_RENDERER, false);
    let terrain = still_frame_writes(&gpu, TERRAIN, false);
    // Each still frame draws the terrain into the G-buffer from where the
    // frame before drew it, so it writes no more than the renderer alone.
    assert_eq!(terrain, renderer);
}

#[test]
fn still_forward_terrain_with_local_shadows_writes_no_extra_uniform_data() {
    if try_init_gpu().is_none() {
        return;
    }
    let gpu = counting_device();
    let renderer = still_frame_writes(&gpu, TERRAIN_RENDERER, true);
    let terrain = still_frame_writes(&gpu, TERRAIN, true);
    assert_eq!(
        terrain, renderer,
        "unchanged local-shadow and forward terrain views must reuse their streamed uniforms"
    );
}
