use super::*;

use crate::gradient::{RAMP_WIDTH, UiGradientImage, UiGradientRamps};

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
            let texture = gpu.create_texture(
                &acacia_rhi::TextureDescriptor::new(
                    acacia_rhi::Extent3d {
                        width: RAMP_WIDTH,
                        height: ramps.height(),
                        depth_or_array_layers: 1,
                    },
                    acacia_rhi::TextureDimension::D2,
                    acacia_rhi::TextureFormat::Rgba8UnormSrgb,
                    acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
                )
                .with_label("ui_gradient_ramps"),
            )?;
            let view = texture.create_view(&acacia_rhi::TextureViewDescriptor::default());
            let bind_groups =
                super::images::image_source_bind_groups(gpu, pipeline_res, &view, "ui_gradient_ramps_bg")?;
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
                origin: acacia_rhi::Origin3d::default(),
                aspect: acacia_rhi::TextureAspect::All,
            },
            ramps.texels(),
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(RAMP_WIDTH * 4),
                rows_per_image: Some(ramps.height()),
            },
            acacia_rhi::Extent3d {
                width: RAMP_WIDTH,
                height: ramps.height(),
                depth_or_array_layers: 1,
            },
        )?;
        entry.revision = Some(ramps.revision());
        Ok(())
    }

    /// Make every gradient image `sources` names resident, and drop every one
    /// it no longer names.
    ///
    /// An image is rasterized once, when it is first named, and kept while
    /// frames go on naming it. One that stops being named is gone for good: its
    /// key is its pixels, so a gradient that changed is a different image, and
    /// keeping the old one would only hold a texture nothing reads again.
    pub fn ensure_gradient_images(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
        sources: &[UiImageSource],
    ) -> Result<(), acacia_gpu::GpuError> {
        self.sources
            .retain(|source, _| !matches!(source, UiImageSource::Gradient(_)) || sources.contains(source));
        for source in sources {
            let UiImageSource::Gradient(image) = source else {
                continue;
            };
            if !self.sources.contains_key(source) {
                let entry = gradient_image_entry(gpu, pipeline_res, image)?;
                self.sources.insert(source.clone(), entry);
            }
        }
        Ok(())
    }
}

/// `image`'s pixels in a texture of their own, stored as the ramps are.
fn gradient_image_entry(
    gpu: &acacia_gpu::GpuDevice,
    pipeline_res: &UiPipelineRes,
    image: &UiGradientImage,
) -> Result<ImageTextureEntry, acacia_gpu::GpuError> {
    let [width, height] = image.size();
    let size = acacia_rhi::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = gpu.create_texture(
        &acacia_rhi::TextureDescriptor::new(
            size,
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8UnormSrgb,
            acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
        )
        .with_label("ui_gradient_image"),
    )?;
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        &image.rasterize(),
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        size,
    )?;
    let view = texture.create_view(&acacia_rhi::TextureViewDescriptor::default());
    let bind_groups = super::images::image_source_bind_groups(gpu, pipeline_res, &view, "ui_gradient_image_bg")?;
    Ok(ImageTextureEntry {
        texture,
        view,
        bind_groups,
        revision: None,
        planar: None,
        sampled: None,
    })
}
