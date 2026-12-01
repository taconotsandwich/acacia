use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Active, Query, Res, ResMut, Resource};
use acacia_gpu::{GpuDevice, GpuError, api};

use crate::VolumetricClouds;
use crate::cloud_noise::{BASE_SIZE, DETAIL_SIZE, volume};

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

pub(crate) fn upload_volume(gpu: &GpuDevice, size: u32, data: &[u8]) -> Result<api::Texture, GpuError> {
    let extent = acacia_rhi::Extent3d {
        width: size,
        height: size,
        depth_or_array_layers: size,
    };
    let texture = gpu.create_texture(
        &acacia_rhi::TextureDescriptor::new(
            extent,
            acacia_rhi::TextureDimension::D3,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::TEXTURE_BINDING
                | acacia_rhi::TextureUsages::COPY_DST
                | acacia_rhi::TextureUsages::COPY_SRC,
        )
        .with_label("cloud noise"),
    )?;
    gpu.write_texture(
        api::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        data,
        acacia_rhi::BufferDataLayout {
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
    state.for_device(&gpu);
    if state.textures.is_some()
        || !clouds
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
