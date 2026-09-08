//! Where a package hands paint the frames it produced.
//!
//! A package that owns a dynamic source holds its pixels; paint owns the
//! texture they land in. Neither should have to name the other's private
//! machinery, so the handover goes through a function pointer paint calls once
//! per frame, exactly the way an image resolver is called for a catalog key.
//!
//! The sink is what the pump is given. It carries the device, the pipeline and
//! the texture table privately, so a pump can offer a frame and read back what
//! was already taken without ever naming a GPU type.

use acacia_ecs::{Resource, World};

use super::{UiDynamicFrame, UiDynamicImageSources, UiDynamicSourceId, UiDynamicSourceRefusal};
use crate::gpu_buffers::UiGpuBuffers;
use crate::pipeline::UiPipelineRes;

/// A package's per-frame handover: read whatever the package knows out of the
/// world, offer the frames it has, and let the sink decide.
pub type UiDynamicFramePump = fn(&World, &mut UiDynamicFrameSink<'_>);

/// Every package that produces frames for a dynamic image source.
///
/// Registered once when the package's plugin is built, and called in
/// registration order from paint's upload, after the pipeline exists and after
/// retired sources have lost their textures.
#[derive(Default)]
pub struct UiDynamicFramePumps {
    pumps: Vec<UiDynamicFramePump>,
}

impl Resource for UiDynamicFramePumps {}

impl UiDynamicFramePumps {
    /// A world with no frame producers.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add `pump` to the end of the run order.
    pub fn register(&mut self, pump: UiDynamicFramePump) {
        self.pumps.push(pump);
    }

    /// How many producers are registered.
    pub fn len(&self) -> usize {
        self.pumps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pumps.is_empty()
    }

    /// The producers, in the order they were registered.
    pub(crate) fn pumps(&self) -> &[UiDynamicFramePump] {
        &self.pumps
    }
}

/// What a pump may do with paint's device: offer frames, and ask what has
/// already been taken.
pub struct UiDynamicFrameSink<'a> {
    gpu: &'a acacia_gpu::GpuDevice,
    pipeline_res: &'a UiPipelineRes,
    sources: &'a UiDynamicImageSources,
    buffers: &'a mut UiGpuBuffers,
}

impl<'a> UiDynamicFrameSink<'a> {
    /// Lend a host's device and image cache to frame producers for this pass.
    pub fn new(
        gpu: &'a acacia_gpu::GpuDevice,
        pipeline_res: &'a UiPipelineRes,
        sources: &'a UiDynamicImageSources,
        buffers: &'a mut UiGpuBuffers,
    ) -> Self {
        Self {
            gpu,
            pipeline_res,
            sources,
            buffers,
        }
    }

    /// The revision resident for `id`, when anything is. A pump that already
    /// knows its own revision can skip building a frame at all.
    pub fn uploaded_revision(&self, id: UiDynamicSourceId) -> Option<u64> {
        self.buffers.dynamic_revision(id)
    }

    /// Offer `frame` for `id`. The pixels are borrowed, so nothing is copied
    /// beyond the device write itself, and a frame whose revision is already
    /// resident is taken as an accepted no-op.
    pub fn submit(
        &mut self,
        id: UiDynamicSourceId,
        frame: UiDynamicFrame<'_>,
    ) -> Result<(), UiDynamicSourceRefusal> {
        self.buffers
            .submit_dynamic_frame(self.gpu, self.pipeline_res, self.sources, id, frame)
    }
}
