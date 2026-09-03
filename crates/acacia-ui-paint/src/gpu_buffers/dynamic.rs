use super::*;

use crate::dynamic_source::{
    UiDynamicFrame, UiDynamicImageSources, UiDynamicSourceFormat, UiDynamicSourceRefusal,
};

impl UiGpuBuffers {
    /// Take one frame for `id`, uploading it into that source's own texture.
    ///
    /// The pixels are the owner's: nothing is copied on the way in beyond the
    /// device write itself. Admission is decided here and only here -- the
    /// source must be registered, the frame must have pixels, and its byte
    /// count must agree with its dimensions -- so an owner is told why a frame
    /// was not taken instead of watching a stale texture.
    ///
    /// A submit whose `revision` matches the one already resident is a no-op,
    /// which is what makes calling this every frame free for a source that has
    /// produced nothing new.
    pub fn submit_dynamic_frame(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
        sources: &UiDynamicImageSources,
        id: UiDynamicSourceId,
        frame: UiDynamicFrame<'_>,
    ) -> Result<(), UiDynamicSourceRefusal> {
        let Some(format) = sources.format(id) else {
            return Err(UiDynamicSourceRefusal::Unregistered);
        };
        if frame.width == 0 || frame.height == 0 {
            return Err(UiDynamicSourceRefusal::ZeroSized);
        }
        let expected = format.frame_bytes(frame.width, frame.height);
        if frame.pixels.len() != expected {
            return Err(UiDynamicSourceRefusal::PixelCountMismatch {
                expected,
                found: frame.pixels.len(),
            });
        }

        let resident = self.dynamic_sources.get(&id);
        if resident.is_some_and(|entry| {
            entry.revision == frame.revision
                && entry.texture.width() == frame.width
                && entry.texture.height() == frame.height
        }) {
            return Ok(());
        }
        let needs_texture = resident.is_none_or(|entry| {
            entry.texture.width() != frame.width || entry.texture.height() != frame.height
        });
        if needs_texture {
            let entry = self
                .create_dynamic_entry(gpu, pipeline_res, format, frame.width, frame.height)
                .map_err(UiDynamicSourceRefusal::Gpu)?;
            self.dynamic_sources.insert(id, entry);
        }

        let entry = self
            .dynamic_sources
            .get_mut(&id)
            .expect("the entry was just created when absent");
        gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: &entry.texture,
                mip_level: 0,
                origin: acacia_gpu::api::Origin3d::default(),
                aspect: acacia_gpu::api::TextureAspect::All,
            },
            frame.pixels,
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
        entry.revision = frame.revision;
        Ok(())
    }

    fn create_dynamic_entry(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
        format: UiDynamicSourceFormat,
        width: u32,
        height: u32,
    ) -> Result<DynamicSourceEntry, acacia_gpu::GpuError> {
        let texture_format = match format {
            UiDynamicSourceFormat::Rgba8 => acacia_gpu::api::TextureFormat::Rgba8UnormSrgb,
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
        let bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("ui_dynamic_source_bg"),
            layout: &pipeline_res.text_bg_layout,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::TextureView(&view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Sampler(&pipeline_res.sampler),
                },
            ],
        })?;
        Ok(DynamicSourceEntry {
            texture,
            view,
            bind_group,
            revision: 0,
        })
    }

    /// The bind group a dynamic source's draws sample from.
    pub fn dynamic_bind_group(&self, id: UiDynamicSourceId) -> Option<&acacia_gpu::api::BindGroup> {
        self.dynamic_sources.get(&id).map(|entry| &entry.bind_group)
    }

    /// Whether `id`'s frames are resident on the device.
    pub fn has_dynamic_source(&self, id: UiDynamicSourceId) -> bool {
        self.dynamic_sources.contains_key(&id)
    }

    /// How many dynamic sources hold GPU objects.
    pub fn dynamic_source_count(&self) -> usize {
        self.dynamic_sources.len()
    }

    /// Drop the GPU objects of every source `sources` no longer holds, so an
    /// element that unmounted takes its texture with it.
    pub fn retain_dynamic_sources(&mut self, sources: &UiDynamicImageSources) {
        self.dynamic_sources.retain(|id, _| sources.contains(*id));
    }

    /// Drop every dynamic source's GPU objects, for example when the bind
    /// group layout they were created from has been replaced. Registration is
    /// untouched, so each source's next frame allocates again and uploads.
    pub fn clear_dynamic_sources(&mut self) {
        self.dynamic_sources.clear();
    }
}
