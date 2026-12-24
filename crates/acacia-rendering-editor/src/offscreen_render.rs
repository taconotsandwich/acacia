use std::path::Path;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_ecs::World;
use acacia_editor_play::{PlayError, RenderedFrame};
use acacia_gpu::{GpuDevice, TextureStore, read_texture_rgba8};
use acacia_render::frame_target::{FrameTarget, FrameTargetDescriptor};

/// How long a frame may wait on the assets its world names.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(30);

/// Draw `app`'s world at `width` by `height` once every asset it names is in,
/// and write the frame to `output`.
pub(crate) fn capture(app: &mut App, width: u32, height: u32, output: &Path) -> Result<RenderedFrame, PlayError> {
    let gpu = app
        .world
        .get_resource::<GpuDevice>()
        .ok_or_else(|| PlayError::backend("no GPU adapter is available for offscreen rendering"))?
        .clone();
    let mut textures = app
        .world
        .get_resource_mut::<TextureStore>()
        .ok_or_else(|| PlayError::backend("texture store is missing"))?;
    let target = FrameTargetDescriptor::game_view(width, height)
        .with_debug_readback()
        .create(&gpu, &mut textures);
    app.world.insert_resource(target);
    settle(app)?;
    save_frame_target(&app.world, output)
}

/// Run frames until one starts and ends with no load in flight, so the
/// frame it draws shows every asset the world names.
pub(crate) fn settle(app: &mut App) -> Result<(), PlayError> {
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    loop {
        let settled = !loading(&app.world);
        let pending = acacia_gpu::PipelineCache::pending_lookups_on_thread();
        app.update();
        let pipelines_ready = acacia_gpu::PipelineCache::pending_lookups_on_thread() == pending;
        if settled && !loading(&app.world) && pipelines_ready {
            app.world
                .get_resource::<FrameTarget>()
                .ok_or_else(|| PlayError::backend("the world has no frame target to read"))?
                .render_result()
                .map_err(|error| PlayError::backend(error.to_string()))?;
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(PlayError::backend(format!(
                "the world's assets or render pipelines were still loading after {}s",
                SETTLE_TIMEOUT.as_secs()
            )));
        }
        std::thread::yield_now();
    }
}

fn loading(world: &World) -> bool {
    world
        .get_resource::<acacia_loader::AssetServer>()
        .is_some_and(|server| server.has_loads_in_flight() || server.has_pending_import_refreshes())
}

/// Write the frame `world`'s frame target holds to `output`.
pub(crate) fn save_frame_target(world: &World, output: &Path) -> Result<RenderedFrame, PlayError> {
    let (Some(gpu), Some(target), Some(textures)) = (
        world.get_resource::<GpuDevice>(),
        world.get_resource::<FrameTarget>(),
        world.get_resource::<TextureStore>(),
    ) else {
        return Err(PlayError::backend("the world has no frame target to read"));
    };
    target
        .render_result()
        .map_err(|error| PlayError::backend(error.to_string()))?;
    let texture = textures
        .texture(target.texture)
        .map_err(|err| PlayError::backend(format!("render target texture missing: {err}")))?;
    let (width, height) = (target.width, target.height);
    let pixels = pollster::block_on(read_texture_rgba8(&gpu, texture, width, height));
    let (non_blank, mean_luma) = acacia_editor_play::summarize_rgba8(&pixels);
    let image = image::RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| PlayError::backend("rendered pixel buffer size mismatch"))?;
    image
        .save(output)
        .map_err(|err| PlayError::backend(format!("failed to write image: {err}")))?;
    Ok(RenderedFrame {
        path: output.to_path_buf(),
        width,
        height,
        non_blank,
        mean_luma,
        failed_loads: Vec::new(),
    })
}
