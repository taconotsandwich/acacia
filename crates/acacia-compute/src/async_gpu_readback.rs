use acacia_gpu::engine::request_render_texture_readback;
use acacia_gpu::{BufferStore, ComputeBufferRegistry, GpuDevice, GpuReadbackRequest, RenderTextureEntry};
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

use crate::{ComputeBuffer, ComputeBufferError};

/// Non-blocking GPU-to-CPU data readback, the twin of C# `AsyncGpuReadback`.
///
/// A request copies the data on the GPU and maps it on a worker thread, so
/// no call waits for the GPU. A script keeps the [`GpuReadbackRequest`] and
/// polls [`GpuReadbackRequest::done`] on later frames, or waits for it with a
/// `BehaviorStep::until` step, then reads the bytes.
///
/// A declared-access script declares `call_write(AsyncGpuReadback)` to
/// request a buffer readback: [`CallAccess`] says what it reaches.
pub struct AsyncGpuReadback;

impl CallAccess for AsyncGpuReadback {
    const READ: &'static [LayoutClaim] = &[];
    const WRITE: &'static [LayoutClaim] = &[
        layout_claim::<GpuDevice>("GpuDevice", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<ComputeBufferRegistry>("ComputeBufferRegistry", CLAIM_AXIS_RESOURCE_WRITE),
        layout_claim::<BufferStore>("BufferStore", CLAIM_AXIS_RESOURCE_WRITE),
    ];
}

impl AsyncGpuReadback {
    /// Request a readback of `source`'s bytes as the GPU holds them when the
    /// copy runs. Data set since the last dispatch is uploaded first, so the
    /// request reads at least what [`ComputeBuffer::set_data`] wrote.
    ///
    /// A queued dispatch runs in `PreRender`, after the scripts, so a request
    /// made in the same update can return the bytes from before it: request on
    /// a later frame to read what the dispatch wrote.
    pub fn request_buffer(
        ctx: &mut ScriptCtx<'_>,
        source: &ComputeBuffer,
    ) -> Result<GpuReadbackRequest, ComputeBufferError> {
        let gpu = ctx
            .resource::<GpuDevice>()
            .ok_or(ComputeBufferError::MissingResource("GpuDevice"))?
            .clone();
        let (buffers, store) = ctx.resources_mut::<(ComputeBufferRegistry, BufferStore)>();
        let mut buffers = buffers.ok_or(ComputeBufferError::MissingResource("ComputeBufferRegistry"))?;
        let mut store = store.ok_or(ComputeBufferError::MissingResource("BufferStore"))?;
        buffers
            .request_readback(source.handle(), &gpu, &mut store)
            .ok_or(ComputeBufferError::GpuBufferUnavailable)
    }

    /// Request a readback of `source`'s color texture. `None` when `source`
    /// has no GPU backing texture, has zero dimensions, uses MSAA, or cannot
    /// submit the copy.
    pub fn request_texture(source: &RenderTextureEntry) -> Option<GpuReadbackRequest> {
        request_render_texture_readback(source)
    }
}

#[cfg(test)]
#[path = "tests/async_gpu_readback.rs"]
mod tests;
