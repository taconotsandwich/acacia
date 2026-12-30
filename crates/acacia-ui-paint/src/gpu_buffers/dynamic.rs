use super::*;
use crate::dynamic_source::{
    UIDynamicFrame, UIDynamicFramePayload, UIDynamicImageSources, UIDynamicSourceError, UIDynamicSourceFormat,
    UIDynamicTextureFrame,
};

#[derive(Default)]
pub(super) struct SlotBindGroupCache {
    entries: HashMap<UIImageSource, Vec<(acacia_gpu::api::Texture, [acacia_gpu::api::BindGroup; 2])>>,
}

impl SlotBindGroupCache {
    pub(super) fn get_or_insert_with(
        &mut self,
        key: &UIImageSource,
        texture: &acacia_gpu::api::Texture,
        build: impl FnOnce() -> Result<[acacia_gpu::api::BindGroup; 2], acacia_gpu::GpuError>,
    ) -> Result<[acacia_gpu::api::BindGroup; 2], acacia_gpu::GpuError> {
        let slots = self.entries.entry(key.clone()).or_default();
        if let Some((_, bind_groups)) = slots.iter().find(|(cached, _)| cached == texture) {
            return Ok(bind_groups.clone());
        }
        let bind_groups = build()?;
        if slots.len() >= acacia_gpu::MAX_TEXTURE_EXCHANGE_SLOTS {
            slots.remove(0);
        }
        slots.push((texture.clone(), bind_groups.clone()));
        Ok(bind_groups)
    }

    pub(super) fn evict(&mut self, key: &UIImageSource) {
        self.entries.remove(key);
    }

    pub(super) fn retain_dynamic(&mut self, sources: &UIDynamicImageSources) {
        self.entries.retain(|source, _| match source {
            UIImageSource::Dynamic(id) => sources.contains(*id),
            UIImageSource::Key(_) | UIImageSource::Id(_) => false,
        });
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
    }

    #[cfg(test)]
    pub(super) fn slot_count(&self, key: &UIImageSource) -> usize {
        self.entries.get(key).map_or(0, Vec::len)
    }
}

impl UIGpuBuffers {
    /// Take one frame for `id`, uploading it into that source's own texture,
    /// or sampling a texture frame where its producer rendered it.
    ///
    /// The pixels are the owner's: nothing is copied on the way in beyond the
    /// device write itself. Whether the frame is admissible at all is decided
    /// on the CPU by [`UIDynamicImageSources::admit`] -- the source must be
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
        pipeline_res: &UIPipelineRes,
        sources: &UIDynamicImageSources,
        id: UIDynamicSourceId,
        frame: UIDynamicFrame<'_>,
    ) -> Result<(), UIDynamicSourceError> {
        let format = sources.admit(id, &frame)?;
        if let UIDynamicFramePayload::Yuv420Planar(planes) = frame.payload {
            return self
                .submit_planar_frame(gpu, pipeline_res, id, &frame, planes)
                .map_err(UIDynamicSourceError::Gpu);
        }
        if let UIDynamicFramePayload::Nv12(nv12) = frame.payload {
            return self.submit_nv12_frame(gpu, pipeline_res, id, frame.revision, nv12);
        }
        if let UIDynamicFramePayload::Texture(texture) = frame.payload {
            return self.submit_texture_frame(gpu, pipeline_res, id, frame.revision, texture);
        }
        let UIDynamicFramePayload::Rgba8(pixels) = frame.payload else {
            unreachable!()
        };
        let key = UIImageSource::Dynamic(id);

        let resident = self.sources.get(&key);
        if resident.is_some_and(|entry| {
            rgba8_entry_is_current(
                entry.revision,
                entry.yuv.is_some(),
                entry.sampled.is_some(),
                [entry.texture.width(), entry.texture.height()],
                frame.revision,
                [frame.width, frame.height],
            )
        }) {
            return Ok(());
        }
        // A texture source's texture is its producer's, never written here.
        let needs_texture = resident.is_none_or(|entry| {
            rgba8_entry_needs_recreate(
                entry.yuv.is_some(),
                entry.sampled.is_some(),
                [entry.texture.width(), entry.texture.height()],
                [frame.width, frame.height],
            )
        });
        if needs_texture {
            self.dynamic_slot_bgs.evict(&key);
            let entry = self
                .create_dynamic_entry(gpu, pipeline_res, format, frame.width, frame.height)
                .map_err(UIDynamicSourceError::Gpu)?;
            self.sources.insert(key.clone(), entry);
        }

        let entry = self
            .sources
            .get_mut(&key)
            .expect("the entry was just created when absent");
        acacia_render::texture_upload::write_rgba8_texture(gpu, &entry.texture, frame.width, frame.height, pixels)
            .map_err(UIDynamicSourceError::Gpu)?;
        entry.revision = Some(frame.revision);
        Ok(())
    }

    /// Sample a frame in the texture its producer rendered it into. Nothing is
    /// uploaded; bind groups for an exchange's slot textures are reused across
    /// frames.
    fn submit_texture_frame(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UIPipelineRes,
        id: UIDynamicSourceId,
        revision: u64,
        texture: UIDynamicTextureFrame<'_>,
    ) -> Result<(), UIDynamicSourceError> {
        let frame = texture.frame;
        ensure_exchange_device(gpu, frame)?;
        let key = UIImageSource::Dynamic(id);
        if self.sources.get(&key).is_some_and(|entry| {
            texture_entry_is_current(entry.revision, entry.yuv.is_some(), entry.sampled.is_some(), revision)
        }) {
            texture.consumer.mark_lent(frame.generation);
            return Ok(());
        }
        let Some(view) = frame.view.whole() else {
            return Err(UIDynamicSourceError::UnsupportedFormat(frame.format));
        };
        if self.sources.get(&key).is_some_and(|entry| {
            texture_slot_cache_stale(
                entry.yuv.is_some(),
                entry.sampled.is_some(),
                [entry.texture.width(), entry.texture.height()],
                entry.texture.format(),
                [frame.width, frame.height],
                frame.texture.format(),
            )
        }) {
            self.dynamic_slot_bgs.evict(&key);
        }
        let bind_groups = self
            .dynamic_slot_bgs
            .get_or_insert_with(&key, &frame.texture, || {
                super::images::image_source_bind_groups(gpu, pipeline_res, view, "ui_texture_source_bg")
            })
            .map_err(UIDynamicSourceError::Gpu)?;
        let sampled = SampledTexture::lend(texture.consumer, frame.generation);
        self.sources.insert(
            key,
            ImageTextureEntry {
                texture: frame.texture.clone(),
                view: view.clone(),
                bind_groups,
                revision: Some(revision),
                yuv: None,
                sampled: Some(sampled),
            },
        );
        Ok(())
    }

    /// Hand every texture source's frame back to its producer as sampled by
    /// the device's latest submission.
    ///
    /// Called before a frame's upload. Each window's draw of the frame before
    /// sampled these entries and was submitted since, so the latest submission
    /// is the one known to come after all of them.
    pub(crate) fn report_sampled_textures(&self, gpu: &acacia_gpu::GpuDevice) -> Result<(), acacia_gpu::GpuError> {
        let mut lent = self
            .sources
            .values()
            .filter_map(|entry| entry.sampled.as_ref())
            .peekable();
        if lent.peek().is_none() {
            return Ok(());
        }
        let Some(submission) = gpu.poll()?.latest_submitted else {
            return Ok(());
        };
        for texture in lent {
            texture.consumer.mark_sampled(texture.generation, submission);
        }
        Ok(())
    }

    fn create_dynamic_entry(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UIPipelineRes,
        format: UIDynamicSourceFormat,
        width: u32,
        height: u32,
    ) -> Result<ImageTextureEntry, acacia_gpu::GpuError> {
        let color_space = match format {
            UIDynamicSourceFormat::Rgba8 => acacia_core::TextureColorSpace::Srgb,
            UIDynamicSourceFormat::Yuv420Planar | UIDynamicSourceFormat::Nv12 | UIDynamicSourceFormat::Texture => {
                unreachable!("only packed frames are uploaded into a texture of their own")
            }
        };
        let (texture, view) =
            acacia_render::texture_upload::create_rgba8_texture(gpu, "ui_dynamic_source", width, height, color_space)?;
        // A dynamic source is bound exactly like a catalog image, sampler
        // policies included: the two kinds keep separate storage lifecycles,
        // not separate sampling rules.
        let bind_groups = super::images::image_source_bind_groups(gpu, pipeline_res, &view, "ui_dynamic_source_bg")?;
        Ok(ImageTextureEntry {
            texture,
            view,
            bind_groups,
            revision: None,
            yuv: None,
            sampled: None,
        })
    }

    /// The frame revision resident for `id`, when its pixels are on the device.
    pub fn dynamic_revision(&self, id: UIDynamicSourceId) -> Option<u64> {
        self.sources
            .get(&UIImageSource::Dynamic(id))
            .and_then(|entry| entry.revision)
    }

    /// Whether `id`'s frames are resident on the device.
    pub fn has_dynamic_source(&self, id: UIDynamicSourceId) -> bool {
        self.sources.contains_key(&UIImageSource::Dynamic(id))
    }

    /// How many dynamic sources hold GPU objects.
    pub fn dynamic_source_count(&self) -> usize {
        self.sources
            .keys()
            .filter(|source| matches!(source, UIImageSource::Dynamic(_)))
            .count()
    }

    /// Drop the GPU objects of every source `sources` no longer holds, so an
    /// element that unmounted takes its texture with it. Catalog images and the
    /// gradients are not addressed by the registry and are left alone.
    pub fn retain_dynamic_sources(&mut self, sources: &UIDynamicImageSources) {
        self.sources.retain(|source, _| match source {
            UIImageSource::Key(_) | UIImageSource::Id(_) => true,
            UIImageSource::Dynamic(id) => sources.contains(*id),
        });
        self.dynamic_slot_bgs.retain_dynamic(sources);
    }

    /// Drop every dynamic source's GPU objects, for example when the bind
    /// group layout they were created from has been replaced. Registration is
    /// untouched, so each source's next frame allocates again and uploads.
    /// Catalog images keep their texture and are rebound instead.
    pub fn clear_dynamic_sources(&mut self) {
        self.sources.retain(|source, _| source.is_catalog());
        self.dynamic_slot_bgs.clear();
    }
}

pub(super) fn texture_slot_cache_stale(
    has_yuv: bool,
    has_sampled: bool,
    cached_size: [u32; 2],
    cached_format: acacia_rhi::TextureFormat,
    frame_size: [u32; 2],
    frame_format: acacia_rhi::TextureFormat,
) -> bool {
    has_yuv || !has_sampled || cached_size != frame_size || cached_format != frame_format
}

pub(super) fn rgba8_entry_is_current(
    revision: Option<u64>,
    has_yuv: bool,
    has_sampled: bool,
    texture_size: [u32; 2],
    frame_revision: u64,
    frame_size: [u32; 2],
) -> bool {
    revision == Some(frame_revision) && !has_yuv && !has_sampled && texture_size == frame_size
}

pub(super) fn rgba8_entry_needs_recreate(
    has_yuv: bool,
    has_sampled: bool,
    texture_size: [u32; 2],
    frame_size: [u32; 2],
) -> bool {
    texture_size != frame_size || has_yuv || has_sampled
}

pub(super) fn texture_entry_is_current(
    revision: Option<u64>,
    has_yuv: bool,
    has_sampled: bool,
    target_revision: u64,
) -> bool {
    revision == Some(target_revision) && !has_yuv && has_sampled
}
