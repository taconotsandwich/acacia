use super::*;

// ---------------------------------------------------------------------------
// Draw list builder: batches rects/text with per-region scissors
// ---------------------------------------------------------------------------

pub(super) struct DrawListBuilder {
    draw_list: UiDrawList,
    current_scissor: Option<[u32; 4]>,
    current_batch_kind: Option<BatchKind>,
    shadow_batch_start: u32,
    rect_batch_start: u32,
    text_batch_start: u32,
    image_batch_start: u32,
    current_image_source: Option<UiImageSource>,
    current_image_sampler: UiImageSampler,
}

impl DrawListBuilder {
    pub(super) fn new() -> Self {
        Self {
            draw_list: UiDrawList::new(),
            current_scissor: None,
            current_batch_kind: None,
            shadow_batch_start: 0,
            rect_batch_start: 0,
            text_batch_start: 0,
            image_batch_start: 0,
            current_image_source: None,
            current_image_sampler: UiImageSampler::default(),
        }
    }

    pub(super) fn set_scissor(&mut self, scissor: Option<[u32; 4]>) {
        if scissor != self.current_scissor {
            self.flush_active();
            self.current_scissor = scissor;
        }
    }

    pub(super) fn batch_len(&self) -> usize {
        self.draw_list.batches.len()
    }

    pub(super) fn push_shadow(&mut self, shadow: UiShadowInstance) {
        self.ensure_batch(BatchKind::Shadow);
        self.draw_list.shadow_instances.push(shadow);
    }

    pub(super) fn push_rect(&mut self, rect: UiRectInstance) {
        self.ensure_batch(BatchKind::Rect);
        self.draw_list.rect_instances.push(rect);
    }

    pub(super) fn push_text(&mut self, text: UiTextInstance) {
        self.ensure_batch(BatchKind::Text);
        self.draw_list.text_instances.push(text);
    }

    pub(super) fn push_image(&mut self, image: UiImageInstance) {
        self.ensure_image_batch(&image.source, image.sampler);
        self.draw_list
            .image_instances
            .push(acacia_ui_paint::UiImageDrawInstance {
                instance: image.instance,
                placement: image.placement,
            });
    }

    /// Push a nine-slice group as its own dedicated image batch (never coalesced
    /// with adjacent images, so its per-batch source descriptor is unambiguous
    /// even when a neighbour uses the same image key). The nine instances are
    /// recorded against the batch index the following flush will create.
    pub(super) fn push_nine_slice(
        &mut self,
        key: &str,
        source: NineSliceSource,
        sampler: UiImageSampler,
        quads: &[UiTextInstance],
    ) {
        // Close any active batch; afterwards `image_batch_start` equals the
        // current image-instance count, so the dedicated batch starts cleanly.
        self.flush_active();
        self.current_batch_kind = Some(BatchKind::Image);
        self.current_image_source = Some(UiImageSource::Asset(key.to_owned()));
        self.current_image_sampler = sampler;
        self.image_batch_start = self.draw_list.image_instances.len() as u32;
        for q in quads {
            self.draw_list
                .image_instances
                .push(acacia_ui_paint::UiImageDrawInstance {
                    instance: *q,
                    placement: UiImagePlacement::Authored,
                });
        }
        let batch_index = self.draw_list.batches.len();
        self.draw_list.nine_slice.insert(batch_index, source);
        self.flush_active();
    }

    pub(super) fn flush(&mut self) {
        self.flush_active();
    }

    pub(super) fn ensure_batch(&mut self, kind: BatchKind) {
        if self.current_batch_kind == Some(kind) {
            return;
        }
        self.flush_active();
        self.current_batch_kind = Some(kind);
        if kind != BatchKind::Image {
            self.current_image_source = None;
        }
    }

    /// Open an image batch bound to `source` sampled under `sampler`.
    ///
    /// The sampler is part of what a batch is bound to, not a property of the
    /// source: one uploaded texture is drawn smooth on one element and
    /// pixelated on another, and the two are simply different batches over the
    /// same pixels.
    pub(super) fn ensure_image_batch(&mut self, source: &UiImageSource, sampler: UiImageSampler) {
        if self.current_batch_kind == Some(BatchKind::Image)
            && self.current_image_source.as_ref() == Some(source)
            && self.current_image_sampler == sampler
        {
            return;
        }
        self.flush_active();
        self.current_batch_kind = Some(BatchKind::Image);
        self.current_image_source = Some(source.clone());
        self.current_image_sampler = sampler;
    }

    pub(super) fn flush_active(&mut self) {
        let Some(kind) = self.current_batch_kind.take() else {
            return;
        };

        let sampler = UiImageSampler::default();
        let (instance_start, instance_count, image_source, image_sampler) = match kind {
            BatchKind::Shadow => {
                let end = self.draw_list.shadow_instances.len() as u32;
                let count = end - self.shadow_batch_start;
                let start = self.shadow_batch_start;
                self.shadow_batch_start = end;
                (start, count, None, sampler)
            }
            BatchKind::Rect => {
                let end = self.draw_list.rect_instances.len() as u32;
                let count = end - self.rect_batch_start;
                let start = self.rect_batch_start;
                self.rect_batch_start = end;
                (start, count, None, sampler)
            }
            BatchKind::Text => {
                let end = self.draw_list.text_instances.len() as u32;
                let count = end - self.text_batch_start;
                let start = self.text_batch_start;
                self.text_batch_start = end;
                (start, count, None, sampler)
            }
            BatchKind::Image => {
                let end = self.draw_list.image_instances.len() as u32;
                let count = end - self.image_batch_start;
                let start = self.image_batch_start;
                self.image_batch_start = end;
                (
                    start,
                    count,
                    self.current_image_source.take(),
                    self.current_image_sampler,
                )
            }
        };

        if instance_count > 0 {
            self.draw_list.batches.push(UiBatch {
                kind,
                instance_start,
                instance_count,
                scissor: self.current_scissor,
                image_source,
                image_sampler,
            });
        }
    }

    pub(super) fn finish(mut self) -> UiDrawList {
        self.flush_active();
        self.draw_list
    }
}
