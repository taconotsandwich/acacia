// ---------------------------------------------------------------------------
// Draw order: the one ordered list the particle pass replays
// ---------------------------------------------------------------------------

impl VfxRenderResources {
    /// Whether anything draws this frame.
    fn has_draws(&self) -> bool {
        !self.draw_order.is_empty()
    }

    /// Whether GPU pools were staged to draw this frame.
    fn has_staged_gpu_draws(&self) -> bool {
        #[cfg(any(feature = "particles2d", feature = "particles3d"))]
        {
            self.gpu_draw_count() > 0
        }
        #[cfg(not(any(feature = "particles2d", feature = "particles3d")))]
        {
            false
        }
    }

    /// The pipeline drawing `shape` with `blend`.
    fn pipeline(&self, shape: PipelineShape, blend: BlendMode) -> &acacia_gpu::api::RenderPipeline {
        self.pipelines.get(shape, blend)
    }

    /// The `@group(2)` bind group every draw selects its slot of.
    fn draw_bind_group(&self) -> Option<&acacia_gpu::api::BindGroup> {
        self.draw_ring.bind_group.as_ref()
    }

    /// Record this frame's draw order and upload each drawn emitter's draw
    /// uniform into the slot matching its place in that order.
    ///
    /// A failed upload draws nothing this frame rather than drawing every
    /// emitter with another one's settings.
    fn set_draw_order(&mut self, gpu: &GpuDevice, ordered: &[(EmitterKey, VfxDrawUniform)]) {
        self.draw_order.clear();
        let uniforms: Vec<VfxDrawUniform> = ordered.iter().map(|(_, uniform)| *uniform).collect();
        if let Err(error) = self.draw_ring.write(gpu, &self.draw_bgl, &uniforms) {
            tracing::warn!(%error, "failed to upload VFX draw uniforms");
            return;
        }
        for (slot, (key, _)) in ordered.iter().enumerate() {
            let offset = self.draw_ring.offset(slot as u32);
            #[cfg(any(feature = "particles2d", feature = "particles3d"))]
            if let Some(entry) = self.gpu_draws.get_mut(key) {
                entry.draw_offset = offset;
                self.draw_order.push(*key);
                continue;
            }
            if let Some(entry) = self.emitter_instances.get_mut(key) {
                entry.draw_offset = offset;
            }
            self.draw_order.push(*key);
        }
    }
}

/// Where an emitter draws among the others this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct DrawRank {
    /// The emitter's `sorting_order`: lower draws first, so higher shows on
    /// top.
    sorting_order: i32,
    /// Squared camera distance, or `None` when its effect sorts nothing.
    depth: Option<f32>,
}

/// The order of this frame's draws. `sorting_order` decides first, lowest
/// first. Within one sorting order, emitters that sort nothing
/// (`SortMode::None`, `depth == None`) draw first, in a stable key order;
/// emitters that sort (every other [`SortMode`]) follow back to front by their
/// squared distance to the camera, ties broken by key. Pure, so the order the
/// draw loop replays is unit-testable without a device.
fn compare_draws(
    (a_key, a): (EmitterKey, DrawRank),
    (b_key, b): (EmitterKey, DrawRank),
) -> std::cmp::Ordering {
    a.sorting_order
        .cmp(&b.sorting_order)
        .then_with(|| match (a.depth, b.depth) {
            (None, None) => a_key.cmp(&b_key),
            (None, Some(_)) => std::cmp::Ordering::Less,
            (Some(_), None) => std::cmp::Ordering::Greater,
            (Some(a), Some(b)) => b.total_cmp(&a).then_with(|| a_key.cmp(&b_key)),
        })
}
