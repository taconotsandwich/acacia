use super::*;

use crate::dynamic_source::{
    UiDynamicFrame, UiDynamicFramePayload, UiDynamicImageSources, UiDynamicSourceFormat,
    UiDynamicSourceRefusal,
};

impl UiGpuBuffers {
    /// Take one frame for `id`, uploading it into that source's own texture.
    ///
    /// The pixels are the owner's: nothing is copied on the way in beyond the
    /// device write itself. Whether the frame is admissible at all is decided
    /// on the CPU by [`UiDynamicImageSources::admit`] -- the source must be
    /// registered, the frame must have pixels, and its byte count must agree
    /// with its dimensions -- so an owner is told why a frame was not taken
    /// instead of watching a stale texture, and is told it in a world with no
    /// device.
    ///
    /// A submit whose `revision` matches the one already resident is a no-op,
    /// which is what makes calling this every frame free for a source that has
    /// produced nothing new.
    pub(crate) fn submit_dynamic_frame(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
        sources: &UiDynamicImageSources,
        id: UiDynamicSourceId,
        frame: UiDynamicFrame<'_>,
    ) -> Result<(), UiDynamicSourceRefusal> {
        let format = sources.admit(id, &frame)?;
        if let UiDynamicFramePayload::Yuv420Planar(planes) = frame.payload {
            return self
                .submit_planar_frame(gpu, pipeline_res, id, &frame, planes)
                .map_err(UiDynamicSourceRefusal::Gpu);
        }
        let UiDynamicFramePayload::Rgba8(pixels) = frame.payload else {
            unreachable!()
        };
        let key = UiImageSource::Dynamic(id);

        let resident = self.sources.get(&key);
        if resident.is_some_and(|entry| {
            entry.revision == Some(frame.revision)
                && entry.planar.is_none()
                && entry.texture.width() == frame.width
                && entry.texture.height() == frame.height
        }) {
            return Ok(());
        }
        let needs_texture = resident.is_none_or(|entry| {
            entry.texture.width() != frame.width
                || entry.texture.height() != frame.height
                || entry.planar.is_some()
        });
        if needs_texture {
            let entry = self
                .create_dynamic_entry(gpu, pipeline_res, format, frame.width, frame.height)
                .map_err(UiDynamicSourceRefusal::Gpu)?;
            self.sources.insert(key.clone(), entry);
        }

        let entry = self
            .sources
            .get_mut(&key)
            .expect("the entry was just created when absent");
        gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: &entry.texture,
                mip_level: 0,
                origin: acacia_gpu::api::Origin3d::default(),
                aspect: acacia_gpu::api::TextureAspect::All,
            },
            pixels,
            acacia_gpu::api::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(frame.width * 4),
                rows_per_image: Some(frame.height),
            },
            acacia_gpu::api::Extent3d {
                width: frame.width,
                height: frame.height,
                depth_or_array_layers: 1,
            },
        )
        .map_err(UiDynamicSourceRefusal::Gpu)?;
        entry.revision = Some(frame.revision);
        Ok(())
    }

    fn create_dynamic_entry(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
        format: UiDynamicSourceFormat,
        width: u32,
        height: u32,
    ) -> Result<ImageTextureEntry, acacia_gpu::GpuError> {
        let texture_format = match format {
            UiDynamicSourceFormat::Rgba8 => acacia_gpu::api::TextureFormat::Rgba8UnormSrgb,
            UiDynamicSourceFormat::Yuv420Planar => {
                unreachable!("planar frames use their plane allocation")
            }
        };
        let texture = gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
            label: Some("ui_dynamic_source"),
            size: acacia_gpu::api::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: acacia_gpu::api::TextureDimension::D2,
            format: texture_format,
            usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING
                | acacia_gpu::api::TextureUsages::COPY_DST,
            view_formats: &[],
        })?;
        let view = texture.create_view(&acacia_gpu::api::TextureViewDescriptor::default());
        // A dynamic source is bound exactly like a catalog image, sampler
        // policies included: the two kinds keep separate storage lifecycles,
        // not separate sampling rules.
        let bind_groups = super::images::image_source_bind_groups(
            gpu,
            pipeline_res,
            &view,
            "ui_dynamic_source_bg",
        )?;
        Ok(ImageTextureEntry {
            texture,
            view,
            bind_groups,
            revision: None,
            planar: None,
        })
    }

    /// The frame revision resident for `id`, when its pixels are on the device.
    pub fn dynamic_revision(&self, id: UiDynamicSourceId) -> Option<u64> {
        self.sources
            .get(&UiImageSource::Dynamic(id))
            .and_then(|entry| entry.revision)
    }

    /// Whether `id`'s frames are resident on the device.
    pub fn has_dynamic_source(&self, id: UiDynamicSourceId) -> bool {
        self.sources.contains_key(&UiImageSource::Dynamic(id))
    }

    /// How many dynamic sources hold GPU objects.
    pub fn dynamic_source_count(&self) -> usize {
        self.sources
            .keys()
            .filter(|source| matches!(source, UiImageSource::Dynamic(_)))
            .count()
    }

    /// Drop the GPU objects of every source `sources` no longer holds, so an
    /// element that unmounted takes its texture with it. Catalog images and the
    /// gradient ramps are not addressed by the registry and are left alone.
    pub fn retain_dynamic_sources(&mut self, sources: &UiDynamicImageSources) {
        self.sources.retain(|source, _| match source {
            UiImageSource::Asset(_) | UiImageSource::GradientRamps => true,
            UiImageSource::Dynamic(id) => sources.contains(*id),
        });
    }

    /// Drop every dynamic source's GPU objects, for example when the bind
    /// group layout they were created from has been replaced. Registration is
    /// untouched, so each source's next frame allocates again and uploads.
    /// Everything paint owns the pixels of -- a catalog image, the gradient
    /// ramps -- keeps its texture and is rebound instead.
    pub fn clear_dynamic_sources(&mut self) {
        self.sources.retain(|source, _| {
            matches!(
                source,
                UiImageSource::Asset(_) | UiImageSource::GradientRamps
            )
        });
    }
}
