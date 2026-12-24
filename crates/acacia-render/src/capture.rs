use acacia_ecs::World;
use acacia_gpu::api::{CommandEncoderDescriptor, TexelCopyTextureInfo};
use acacia_gpu::{GpuDevice, GpuTextureId, TexturePool, TextureStore};
use acacia_rhi::{Extent3d, Origin3d, TextureAspect, TextureDimension, TextureUsages};

use crate::CameraViewportPixels;
use crate::graph::RhiRenderGraph;

pub const SCENE_COLOR_GRAPH_TEXTURE: &str = "hdr";

/// Return whether the capture itself requested this retention, so it can
/// release the scene color after copying while preserving feature history.
pub(crate) struct CaptureSource {
    name: String,
    release: bool,
}

pub(crate) fn keep_capture_source(graph: &mut RhiRenderGraph) -> CaptureSource {
    let name = graph.scene_color().to_owned();
    let release = !graph.kept.contains(&name);
    graph.keep_texture(&name);
    CaptureSource { name, release }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum CaptureError {
    #[error("capture output did not produce scene color")]
    MissingSceneColor,
    #[error("{0}")]
    Gpu(#[from] acacia_gpu::GpuError),
    #[error("scene color and capture target must share a format and be single-sampled")]
    IncompatibleFormatOrSamples,
    #[error("scene color must cover exactly the capture viewport")]
    ViewportMismatch,
    #[error("capture textures require copy source and destination usage")]
    MissingCopyUsage,
}

pub(crate) fn finish_capture(
    world: &mut World,
    mut kept: Vec<(String, GpuTextureId)>,
    target: GpuTextureId,
    viewport: CameraViewportPixels,
    source: CaptureSource,
) -> (Vec<(String, GpuTextureId)>, Result<(), CaptureError>) {
    let scene = kept.iter().position(|(name, _)| name == &source.name);
    let result = if let Some(index) = scene {
        let result = copy_scene(world, kept[index].1, target, viewport);
        if source.release
            && let Some(mut pool) = world.get_resource_mut::<TexturePool>()
        {
            let (_, texture) = kept.remove(index);
            pool.release(texture);
        }
        result
    } else if world.get_resource::<GpuDevice>().is_some() {
        Err(CaptureError::MissingSceneColor)
    } else {
        Ok(())
    };
    (kept, result)
}

fn copy_scene(
    world: &World,
    source: GpuTextureId,
    target: GpuTextureId,
    viewport: CameraViewportPixels,
) -> Result<(), CaptureError> {
    let (Some(gpu), Some(textures)) = (world.get_resource::<GpuDevice>(), world.get_resource::<TextureStore>()) else {
        return Ok(());
    };
    let source = textures.texture(source)?;
    let target = textures.texture(target)?;
    if source.format() != target.format() || source.sample_count() != 1 || target.sample_count() != 1 {
        return Err(CaptureError::IncompatibleFormatOrSamples);
    }
    if source.dimension() != TextureDimension::D2
        || target.dimension() != TextureDimension::D2
        || source.size().depth_or_array_layers != 1
        || target.size().depth_or_array_layers != 1
        || source.width() != viewport.width
        || source.height() != viewport.height
        || viewport.x.saturating_add(viewport.width) > target.width()
        || viewport.y.saturating_add(viewport.height) > target.height()
    {
        return Err(CaptureError::ViewportMismatch);
    }
    if !source.usage().contains(TextureUsages::COPY_SRC) || !target.usage().contains(TextureUsages::COPY_DST) {
        return Err(CaptureError::MissingCopyUsage);
    }
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("capture_scene_color"),
    });
    encoder.copy_texture_to_texture(
        TexelCopyTextureInfo {
            texture: source,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        TexelCopyTextureInfo {
            texture: target,
            mip_level: 0,
            origin: Origin3d {
                x: viewport.x,
                y: viewport.y,
                z: 0,
            },
            aspect: TextureAspect::All,
        },
        Extent3d {
            width: viewport.width,
            height: viewport.height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish()).map(|_| ()).map_err(CaptureError::from)
}

#[cfg(test)]
#[path = "tests/capture.rs"]
mod tests;
