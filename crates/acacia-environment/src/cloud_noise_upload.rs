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

impl CloudNoiseState {
    fn for_device(&mut self, gpu: &GpuDevice) {
        if self.device != Some(gpu.id()) {
            self.textures = None;
            self.device = Some(gpu.id());
        }
    }

    /// The pre-frame scan and an actually positive resolved field share
    /// this one device/noise cache, while preparation still owns the stores.
    pub(crate) fn ensure(&mut self, gpu: &GpuDevice) -> Result<(), GpuError> {
        self.for_device(gpu);
        if self.textures.is_none() {
            let base = upload_volume(gpu, BASE_SIZE, &volume(BASE_SIZE, false))?;
            let detail = upload_volume(gpu, DETAIL_SIZE, &volume(DETAIL_SIZE, true))?;
            self.textures = Some(Arc::new([base, detail]));
        }
        Ok(())
    }
}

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

impl CloudNoiseState {
    pub(crate) fn ensure(&mut self, gpu: &GpuDevice) -> Result<(), GpuError> {
        if self.device != Some(gpu.id()) {
            self.textures = None;
            self.device = Some(gpu.id());
        }
        if self.textures.is_none() {
            let base = upload_volume(gpu, BASE_SIZE, &volume(BASE_SIZE, false))?;
            let detail = upload_volume(gpu, DETAIL_SIZE, &volume(DETAIL_SIZE, true))?;
            self.textures = Some(Arc::new([base, detail]));
        }
        Ok(())
    }
}

pub(crate) fn prepare_cloud_noise(
    clouds: Query<'_, (Entity, &VolumetricClouds), Active>,
    gpu: Option<Res<'_, GpuDevice>>,
    mut state: ResMut<'_, CloudNoiseState>,
) {
    let Some(gpu) = gpu else { return };
    if !clouds
        .iter()
        .any(|(_, cloud)| cloud.validate().is_ok() && cloud.coverage > 0.0)
    {
        return;
    }
    if let Err(error) = state.ensure(&gpu) {
        tracing::warn!("Cloud noise upload failed: {error}");
    }
}

#[cfg(test)]
#[path = "tests/cloud_noise_upload/mod.rs"]
mod tests;
