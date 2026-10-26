use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Active, Query, Res, ResMut, Resource};
use acacia_gpu::{api, GpuDevice, GpuError};

use crate::cloud_noise::{volume, BASE_SIZE, DETAIL_SIZE};
use crate::VolumetricClouds;

#[derive(Default)]
pub(crate) struct CloudNoiseState {
    pub(crate) textures: Option<Arc<[api::Texture; 2]>>,
    device: Option<acacia_gpu::GpuDeviceId>,
}

impl Resource for CloudNoiseState {}

pub(crate) fn upload_volume(
    gpu: &GpuDevice,
    size: u32,
    data: &[u8],
) -> Result<api::Texture, GpuError> {
    let extent = api::Extent3d {
        width: size,
        height: size,
        depth_or_array_layers: size,
    };
    let texture = gpu.create_texture(&api::TextureDescriptor {
        label: Some("cloud noise"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: api::TextureDimension::D3,
        format: api::TextureFormat::Rgba8Unorm,
        usage: api::TextureUsages::TEXTURE_BINDING
            | api::TextureUsages::COPY_DST
            | api::TextureUsages::COPY_SRC,
        view_formats: &[],
    })?;
    gpu.write_texture(
        api::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: api::Origin3d::default(),
            aspect: api::TextureAspect::All,
        },
        data,
        api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size * 4),
            rows_per_image: Some(size),
        },
        extent,
    )?;
    Ok(texture)
}

pub(crate) fn prepare_cloud_noise(
    clouds: Query<'_, (Entity, &VolumetricClouds), Active>,
    gpu: Option<Res<'_, GpuDevice>>,
    mut state: ResMut<'_, CloudNoiseState>,
) {
    let Some(gpu) = gpu else {
        return;
    };
    if state.device != Some(gpu.id()) {
        state.textures = None;
        state.device = Some(gpu.id());
    }
    if state.textures.is_some()
        || !clouds
            .iter()
            .any(|(_, cloud)| cloud.validate().is_ok() && cloud.coverage > 0.0)
    {
        return;
    }
    let base = upload_volume(&gpu, BASE_SIZE, &volume(BASE_SIZE, false));
    let detail = upload_volume(&gpu, DETAIL_SIZE, &volume(DETAIL_SIZE, true));
    match (base, detail) {
        (Ok(base), Ok(detail)) => state.textures = Some(Arc::new([base, detail])),
        (Err(error), _) | (_, Err(error)) => tracing::warn!("Cloud noise upload failed: {error}"),
    }
}

#[cfg(test)]
#[path = "tests/cloud_noise_upload/mod.rs"]
mod tests;
