use super::*;

use crate::gradient::{UiGradientRamps, RAMP_WIDTH};

impl UiGpuBuffers {
    /// Make the rasterized gradient ramps resident, uploading them when the
    /// store has rows the device does not.
    ///
    /// The ramps are one entry in the same source table every image uses, so
    /// they are bound, rebound after a layout swap and sampled by exactly the
    /// path a catalog image is. Rows are only ever appended, so a resident copy
    /// is current whenever it was uploaded at the store's revision, and only a
    /// store that has outgrown its texture pays for a new one.
    ///
    /// RGB texels use sRGB storage to retain dark-color precision. Texture
    /// sampling decodes them to the same linear values carried by rect fills.
    /// Alpha remains linear through storage and sampling.
    pub fn ensure_gradient_ramps(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
        ramps: &UiGradientRamps,
    ) -> Result<(), acacia_gpu::GpuError> {
        if ramps.is_empty() {
            return Ok(());
        }
        let resident = self.sources.get(&UiImageSource::GradientRamps);
        if resident.is_some_and(|entry| entry.revision == Some(ramps.revision())) {
            return Ok(());
        }
        if resident.is_none_or(|entry| entry.texture.height() != ramps.height()) {
            let texture = gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
                label: Some("ui_gradient_ramps"),
                size: acacia_gpu::api::Extent3d {
                    width: RAMP_WIDTH,
                    height: ramps.height(),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: acacia_gpu::api::TextureDimension::D2,
                format: acacia_gpu::api::TextureFormat::Rgba8UnormSrgb,
                usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING
                    | acacia_gpu::api::TextureUsages::COPY_DST,
                view_formats: &[],
            })?;
            let view = texture.create_view(&acacia_gpu::api::TextureViewDescriptor::default());
            let bind_groups = super::images::image_source_bind_groups(
                gpu,
                pipeline_res,
                &view,
                "ui_gradient_ramps_bg",
            )?;
            self.sources.insert(
                UiImageSource::GradientRamps,
                ImageTextureEntry {
                    texture,
                    view,
                    bind_groups,
                    revision: None,
                    planar: None,
                    sampled: None,
                },
            );
        }

        let Some(entry) = self.sources.get_mut(&UiImageSource::GradientRamps) else {
            return Ok(());
        };
        gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: &entry.texture,
                mip_level: 0,
                origin: acacia_gpu::api::Origin3d::default(),
                aspect: acacia_gpu::api::TextureAspect::All,
            },
            ramps.texels(),
            acacia_gpu::api::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(RAMP_WIDTH * 4),
                rows_per_image: Some(ramps.height()),
            },
            acacia_gpu::api::Extent3d {
                width: RAMP_WIDTH,
                height: ramps.height(),
                depth_or_array_layers: 1,
            },
        )?;
        entry.revision = Some(ramps.revision());
        Ok(())
    }
}
