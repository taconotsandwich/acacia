use super::*;
// ---------------------------------------------------------------------------
// Draw list builder: batches rects/text with per-region scissors
// ---------------------------------------------------------------------------

pub(super) struct DrawListBuilder {
    draw_list: UIDrawList,
    /// The clips the walk has open, innermost last. The nesting behind them
    /// lives in the draw list's own tree; this is only the path down it.
    open_clips: Vec<ClipId>,
    current_clip: ClipId,
    /// The layers the walk has open, innermost last. The nesting behind them
    /// lives in the draw list's own tree; this is only the path down it.
    open_layers: Vec<UILayerId>,
    current_layer: UILayerId,
    current_canvas: Option<acacia_ui_paint::UIDrawEntryId>,
    current_batch_kind: Option<BatchKind>,
    shadow_batch_start: u32,
    rect_batch_start: u32,
    path_batch_start: u32,
    text_batch_start: u32,
    image_batch_start: u32,
    gradient_batch_start: u32,
    current_image_source: Option<UIImageSource>,
    current_image_sampler: UIImageSampler,
    current_transform: Option<[f32; 16]>,
    current_view_slot: u32,
    /// The distinct transforms the canvas being built has asked for, in the
    /// order it first asked for each. A batch's view slot is its transform's
    /// place here, counted from one, so slot zero is always the canvas's own
    /// untransformed view.
    canvas_transforms: Vec<[f32; 16]>,
    /// The gradients pushed so far, still carrying their whole normalized
    /// form rather than a ramp row.
    ///
    /// A row is asked of the store once, in [`DrawListBuilder::finish`], where
    /// the caller can lend it: paint walks a tree of cached geometry and
    /// nothing along that walk would have anywhere to put a borrow of a store
    /// that has to stay borrowed for the whole frame. Rows are handed out in
    /// this list's order, so the batch ranges built while walking still name
    /// the instances they named.
    gradient_sources: Vec<UIGradientQuad>,
    /// What maps the canvas being walked into the canvas its batches are
    /// drawn in, while the walk is inside a canvas mounted at an element.
    /// Everything stated in canvas space -- a transform, a clip, the box a
    /// layer grows to hold -- goes through it on the way in.
    base: Option<acacia_ui_style::Transform>,
}

/// What [`DrawListBuilder::enter_mount`] replaced, for the matching
/// [`DrawListBuilder::leave_mount`] to put back.
pub(super) struct MountScope {
    base: Option<acacia_ui_style::Transform>,
}

impl DrawListBuilder {
    pub(super) fn new() -> Self {
        Self {
            draw_list: UIDrawList::new(),
            open_clips: Vec::new(),
            current_clip: ClipId::ROOT,
            open_layers: Vec::new(),
            current_layer: UILayerId::ROOT,
            current_canvas: None,
            current_batch_kind: None,
            shadow_batch_start: 0,
            rect_batch_start: 0,
            path_batch_start: 0,
            text_batch_start: 0,
            image_batch_start: 0,
            gradient_batch_start: 0,
            current_image_source: None,
            current_image_sampler: UIImageSampler::default(),
            current_transform: None,
            current_view_slot: 0,
            canvas_transforms: Vec::new(),
            gradient_sources: Vec::new(),
            base: None,
        }
    }

    /// Walk a canvas mounted inside the one being built, whose own canvas
    /// space reaches this one through `to_host`.
    ///
    /// Its batches join this canvas's: they are drawn under its view, in its
    /// layers and inside the clips it has open, so the mounted canvas is in
    /// its host's paint order at the element it is mounted at.
    pub(super) fn enter_mount(&mut self, to_host: acacia_ui_style::Transform) -> MountScope {
        let scope = MountScope { base: self.base };
        self.base = Some(self.base.map_or(to_host, |base| to_host.then(base)));
        scope
    }

    /// Return to the canvas the matching [`Self::enter_mount`] left.
    pub(super) fn leave_mount(&mut self, scope: MountScope) {
        self.base = scope.base;
    }

    /// What maps the canvas being walked into the one its batches are drawn
    /// in, or `None` outside every mounted canvas.
    pub(super) fn base(&self) -> Option<acacia_ui_style::Transform> {
        self.base
    }

    /// Begin the batches of one canvas, whose view slots are numbered from its
    /// own first view matrix.
    ///
    /// One builder collects every canvas of a frame into one draw list, but
    /// each canvas is drawn under a view matrix of its own, so the numbering
    /// starts again here rather than running across the whole list.
    pub(super) fn begin_canvas(&mut self, canvas: acacia_ui_paint::UIDrawEntryId) {
        self.current_canvas = Some(canvas);
        self.flush_active();
        self.current_transform = None;
        self.current_view_slot = 0;
        self.canvas_transforms.clear();
        self.open_layers.clear();
        self.current_layer = UILayerId::ROOT;
    }

    /// How many view matrices the canvas being built needs: its own, and one
    /// for each distinct transform its batches are drawn through.
    pub(super) fn canvas_view_count(&self) -> u32 {
        self.canvas_transforms.len() as u32 + 1
    }

    /// Draw what follows through `transform`, or where it was built when there
    /// is none.
    ///
    /// A transform breaks the batch exactly as a scissor does, because both
    /// are state the whole batch shares. What it does not do is touch the
    /// instances: they stay in the space they were tessellated in, and the
    /// transform reaches the GPU as the view matrix the batch samples.
    pub(super) fn set_transform(&mut self, transform: Option<[f32; 16]>) {
        let transform = match (transform, self.base) {
            (transform, None) => transform,
            (None, Some(base)) => Some(base.matrix()),
            (Some(matrix), Some(base)) => Some(acacia_ui_style::Transform::from_matrix(matrix).then(base).matrix()),
        };
        if transform == self.current_transform {
            return;
        }
        self.flush_active();
        self.current_transform = transform;
        self.current_view_slot = match transform {
            None => 0,
            Some(matrix) => match self.canvas_transforms.iter().position(|known| *known == matrix) {
                Some(index) => index as u32 + 1,
                None => {
                    self.canvas_transforms.push(matrix);
                    self.canvas_transforms.len() as u32
                }
            },
        };
    }

    /// Clip everything pushed from here until the matching [`Self::pop_clip`]
    /// to `rect`, inside whatever already clipped it.
    pub(super) fn push_clip(&mut self, rect: [f32; 4]) {
        self.push_clip_shape(ClipShape::Rect(rect));
    }

    /// The same, for a clip a scissor rectangle cannot state. The walk pushes
    /// and pops it exactly as it does a rectangle; what a shaped clip costs to
    /// draw is settled where the batch is drawn, not here.
    pub(super) fn push_clip_shape(&mut self, shape: ClipShape) {
        let shape = match self.base {
            Some(base) => super::mount::map_clip(shape, base),
            None => shape,
        };
        let clip = self.draw_list.clips.push_shape(self.current_clip, shape);
        self.open_clips.push(clip);
        self.enter_clip(clip);
    }

    pub(super) fn pop_clip(&mut self) {
        self.open_clips.pop();
        let clip = self.open_clips.last().copied().unwrap_or(ClipId::ROOT);
        self.enter_clip(clip);
    }

    pub(super) fn clip_depth(&self) -> usize {
        self.open_clips.len()
    }

    pub(super) fn pop_clips_to(&mut self, depth: usize) {
        if self.open_clips.len() > depth {
            self.open_clips.truncate(depth);
            let clip = self.open_clips.last().copied().unwrap_or(ClipId::ROOT);
            self.enter_clip(clip);
        }
    }

    pub(super) fn with_clips<R>(&mut self, shapes: &[ClipShape], f: impl FnOnce(&mut Self) -> R) -> R {
        let depth = self.clip_depth();
        for shape in shapes {
            self.push_clip_shape(shape.clone());
        }
        let result = f(self);
        self.pop_clips_to(depth);
        result
    }

    /// Isolate everything pushed from here until the matching
    /// [`Self::pop_layer`] into a layer of its own.
    ///
    /// `effect` is what composites the layer, and `reach` is how far outside
    /// the subtree's own boxes that effect reads. Nothing about a batch
    /// changes on the way in: it keeps the clip it was under, the transform it
    /// is drawn through and the image identity it samples, which is what
    /// carries all three across the boundary.
    pub(super) fn push_layer(&mut self, reach: f32, chain: Vec<UIEffect>) -> UILayerId {
        // A batch is drawn wholly inside a layer or wholly outside it, so the
        // one being built ends where the boundary is.
        self.flush_active();
        let start = self.draw_list.batches.len();
        let layer = self.draw_list.layers.open(self.current_layer, start, reach);
        if let Some(canvas) = self.current_canvas {
            self.draw_list.layers.set_canvas(layer, canvas);
        }
        self.draw_list.layers.set_chain(layer, chain);
        self.draw_list.layers.set_boundary_clip(layer, self.current_clip);
        self.open_layers.push(layer);
        self.current_layer = layer;
        layer
    }

    pub(super) fn set_layer_mask_placement(&mut self, layer: UILayerId, placement: UIMaskPlacement) {
        self.draw_list.layers.set_mask_placement(layer, placement);
    }

    /// Close the innermost open layer at the batch the walk has reached.
    pub(super) fn pop_layer(&mut self) {
        self.flush_active();
        let Some(layer) = self.open_layers.pop() else {
            return;
        };
        let end = self.draw_list.batches.len();
        self.draw_list.layers.close(layer, end);
        self.current_layer = self.open_layers.last().copied().unwrap_or(UILayerId::ROOT);
    }

    /// Record that a box covering `rect` in canvas space was drawn, growing
    /// every layer the walk has open to hold it.
    ///
    /// Only the walk can say this. Instances are tessellated in the space of
    /// the box that emitted them, and it is the walk that knows what maps that
    /// space into the canvas -- which is the space a surface is sized in.
    pub(super) fn grow_layers(&mut self, rect: [f32; 4]) {
        self.grow_drawn(self.base.map_or(rect, |base| base.map_rect(rect)));
    }

    /// The same, for a rectangle already in the space the batches are drawn
    /// in.
    fn grow_drawn(&mut self, rect: [f32; 4]) {
        for layer in &self.open_layers {
            self.draw_list.layers.grow(*layer, rect);
        }
    }

    /// The same, for a rectangle in the space of the instances being pushed.
    /// It is mapped through the batch's whole transform, mount included, so
    /// it lands where those instances are drawn.
    pub(super) fn grow_layers_by_instances(&mut self, rect: [f32; 4]) {
        let rect = self.current_transform.map_or(rect, |matrix| {
            acacia_ui_style::Transform::from_matrix(matrix).map_rect(rect)
        });
        self.grow_drawn(rect);
    }

    /// Drop every open clip, so what is pushed next is cut by nothing.
    pub(super) fn clip_to_root(&mut self) {
        self.open_clips.clear();
        self.enter_clip(ClipId::ROOT);
    }

    /// A batch is drawn under exactly one clip, so changing clip ends the one
    /// being built.
    fn enter_clip(&mut self, clip: ClipId) {
        if clip != self.current_clip {
            self.flush_active();
            self.current_clip = clip;
        }
    }

    pub(super) fn batch_len(&self) -> usize {
        self.draw_list.batches.len()
    }

    pub(super) fn push_shadow_with_extra(
        &mut self,
        shadow: UIShadowInstance,
        extra: Option<acacia_ui_paint::UIShadowExtra>,
    ) {
        let bounds = [shadow.position[0], shadow.position[1], shadow.size[0], shadow.size[1]];
        // An isolated effect must retain the halo outside the element's box.
        self.grow_layers_by_instances(bounds);
        self.ensure_batch(BatchKind::Shadow);
        if let Some(extra) = extra {
            let index = self.draw_list.shadow_instances.len();
            self.draw_list.shadow_extras.insert(index, extra);
        }
        self.draw_list.shadow_instances.push(shadow);
    }

    pub(super) fn push_path_vertex(&mut self, vertex: acacia_ui_paint::UIPathVertex) {
        self.ensure_batch(BatchKind::Path);
        self.draw_list.path_vertices.push(vertex);
    }

    pub(super) fn push_rect(&mut self, rect: UIRectInstance) {
        self.ensure_batch(BatchKind::Rect);
        self.draw_list.rect_instances.push(rect);
    }

    pub(super) fn push_rect_with_border(
        &mut self,
        rect: UIRectInstance,
        border: Option<acacia_ui_paint::UIRectBorder>,
    ) {
        self.ensure_batch(BatchKind::Rect);
        if let Some(border) = border {
            let index = self.draw_list.rect_instances.len();
            self.draw_list.rect_borders.insert(index, border);
        }
        self.draw_list.rect_instances.push(rect);
    }

    pub(super) fn push_gradient(&mut self, gradient: UIGradientQuad) {
        self.ensure_batch(BatchKind::Gradient);
        self.gradient_sources.push(gradient);
    }

    pub(super) fn push_text(&mut self, text: UITextInstance, sampler: UIImageSampler) {
        self.ensure_text_batch(sampler);
        self.draw_list.text_instances.push(text);
    }

    pub(super) fn push_line_text_with_sdf(
        &mut self,
        text: UITextInstance,
        baseline: Option<f32>,
        sdf_px_range: f32,
        sampler: UIImageSampler,
    ) {
        let index = self.draw_list.text_instances.len();
        if let Some(baseline) = baseline {
            self.draw_list.text_baselines.insert(index, baseline);
        }
        if sdf_px_range > 0.0 {
            self.draw_list.text_sdf_ranges.insert(index, sdf_px_range);
        }
        self.push_text(text, sampler);
    }

    pub(super) fn push_line_rect(&mut self, rect: UIRectInstance, baseline: Option<f32>) {
        if let Some(baseline) = baseline {
            self.draw_list
                .rect_baselines
                .insert(self.draw_list.rect_instances.len(), baseline);
        }
        self.push_rect(rect);
    }

    pub(super) fn push_image_with_radii(&mut self, image: UIImageInstance, corner_radii: [[f32; 2]; 4]) {
        self.ensure_image_batch(&image.source, image.sampler);
        if corner_radii.iter().any(|&[rx, ry]| rx > 0.0 && ry > 0.0) {
            let index = self.draw_list.image_instances.len();
            self.draw_list.image_corner_radii.insert(index, corner_radii);
        }
        self.draw_list
            .image_instances
            .push(acacia_ui_paint::UIImageDrawInstance {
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
        sampler: UIImageSampler,
        quads: &[UITextInstance],
    ) {
        // Close any active batch; afterwards `image_batch_start` equals the
        // current image-instance count, so the dedicated batch starts cleanly.
        self.flush_active();
        self.current_batch_kind = Some(BatchKind::Image);
        self.current_image_source = Some(UIImageSource::Key(key.to_owned()));
        self.current_image_sampler = sampler;
        self.image_batch_start = self.draw_list.image_instances.len() as u32;
        for q in quads {
            self.draw_list
                .image_instances
                .push(acacia_ui_paint::UIImageDrawInstance {
                    instance: *q,
                    placement: UIImagePlacement::Authored,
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
        if !matches!(kind, BatchKind::Image | BatchKind::Text) {
            self.current_image_sampler = UIImageSampler::default();
        }
    }

    pub(super) fn ensure_text_batch(&mut self, sampler: UIImageSampler) {
        if self.current_batch_kind == Some(BatchKind::Text) && self.current_image_sampler == sampler {
            return;
        }
        self.flush_active();
        self.current_batch_kind = Some(BatchKind::Text);
        self.current_image_source = None;
        self.current_image_sampler = sampler;
    }

    /// Open an image batch bound to `source` sampled under `sampler`.
    ///
    /// The sampler is part of what a batch is bound to, not a property of the
    /// source: one uploaded texture is drawn smooth on one element and
    /// pixelated on another, and the two are simply different batches over the
    /// same pixels.
    pub(super) fn ensure_image_batch(&mut self, source: &UIImageSource, sampler: UIImageSampler) {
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

        let sampler = UIImageSampler::default();
        let (instance_start, instance_count, image_source, image_sampler) = match kind {
            BatchKind::Shadow => {
                let end = self.draw_list.shadow_instances.len() as u32;
                let count = end - self.shadow_batch_start;
                let start = self.shadow_batch_start;
                self.shadow_batch_start = end;
                (start, count, None, sampler)
            }
            BatchKind::Path => {
                let end = self.draw_list.path_vertices.len() as u32;
                let start = self.path_batch_start;
                self.path_batch_start = end;
                (start, end - start, None, sampler)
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
                (start, count, None, self.current_image_sampler)
            }
            BatchKind::Gradient => {
                let end = self.gradient_sources.len() as u32;
                let count = end - self.gradient_batch_start;
                let start = self.gradient_batch_start;
                self.gradient_batch_start = end;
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
            self.draw_list.batches.push(UIBatch {
                kind,
                instance_start,
                instance_count,
                clip: self.current_clip,
                image_source,
                image_sampler,
                transform: self.current_transform,
                view_slot: self.current_view_slot,
            });
        }
    }

    /// Close the last batch and pack gradient colour stops into the draw list's
    /// shared stop table on the way out.
    ///
    /// Two elements whose normalized stops match share the same range in
    /// `gradient_stops`, however differently their colour lines run.
    pub(super) fn finish(mut self) -> UIDrawList {
        self.flush_active();
        let mut ranges: HashMap<Box<[u8]>, (u32, u32)> = HashMap::new();
        for quad in &self.gradient_sources {
            let key = quad.gradient.stops_key();
            let (stop_start, stop_count) = if let Some(&range) = ranges.get(&key) {
                range
            } else {
                let start = self.draw_list.gradient_stops.len() as u32;
                let stops = quad.gradient.stops();
                let count = stops.len() as u32;
                self.draw_list
                    .gradient_stops
                    .extend(stops.iter().copied().map(UIGradientStopGpu::from));
                ranges.insert(key, (start, count));
                (start, count)
            };
            self.draw_list.gradient_instances.push(UIGradientDrawInstance {
                position: quad.position,
                size: quad.size,
                corner_radii: quad.corner_radii,
                color: quad.color,
                geometry: quad.gradient.geometry(),
                stop_start,
                stop_count,
                repeating: quad.gradient.is_repeating(),
                color_space: quad.gradient.color_space(),
            });
        }
        self.draw_list
    }
}
