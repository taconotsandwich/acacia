use acacia_gpu::{BufferReadbackQueue, ComputeBufferRegistry, GpuReadbackRequest, TextureReadbackQueue};
use acacia_rendering_script::RuntimeRenderTexture;
use acacia_rendering_script::engine::runtime_render_texture_handle;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

use crate::{ComputeBuffer, ComputeBufferError};

/// Non-blocking GPU-to-CPU data readback, the twin of C# `AsyncGpuReadback`.
///
/// A request queues the copy for the host to submit in `Phase::PostRender`
/// after this frame's compute dispatches and rendering, then maps the staging
/// copy on a worker thread so no script call waits for the GPU. A script keeps
/// the [`GpuReadbackRequest`] and polls [`GpuReadbackRequest::done`] on later
/// frames, or waits for it with a `BehaviorStep::until`, then reads the bytes.
///
/// A declared-access script declares `call_write(AsyncGpuReadback)` to
/// request a buffer or render texture readback: [`CallAccess`] says what it
/// reaches.
pub struct AsyncGpuReadback;

impl CallAccess for AsyncGpuReadback {
    const READ: &'static [LayoutClaim] = &[layout_claim::<ComputeBufferRegistry>(
        "ComputeBufferRegistry",
        CLAIM_AXIS_RESOURCE_READ,
    )];
    const WRITE: &'static [LayoutClaim] = &[
        layout_claim::<BufferReadbackQueue>("BufferReadbackQueue", CLAIM_AXIS_RESOURCE_WRITE),
        layout_claim::<TextureReadbackQueue>("TextureReadbackQueue", CLAIM_AXIS_RESOURCE_WRITE),
    ];
}

impl AsyncGpuReadback {
    /// Queue a readback of `source`'s bytes for the host to submit in
    /// `Phase::PostRender`, after this frame's compute dispatches and render
    /// passes. No GPU call runs inside this method.
    ///
    /// If no dispatch ran for `source`, pending data from
    /// [`ComputeBuffer::set_data`] is uploaded before the copy runs. A dead
    /// handle fails immediately.
    pub fn request_buffer(
        ctx: &mut ScriptCtx<'_>,
        source: &ComputeBuffer,
    ) -> Result<GpuReadbackRequest, ComputeBufferError> {
        let buffers = ctx
            .resource::<ComputeBufferRegistry>()
            .ok_or(ComputeBufferError::MissingResource("ComputeBufferRegistry"))?;
        if buffers.get(source.handle()).is_none() {
            return Err(ComputeBufferError::GpuBufferUnavailable);
        }
        drop(buffers);
        let mut queue = ctx
            .resource_mut::<BufferReadbackQueue>()
            .ok_or(ComputeBufferError::MissingResource("BufferReadbackQueue"))?;
        Ok(queue.enqueue(source.handle()))
    }

    /// Queue a readback of `source`'s color texture for the host to submit in
    /// `Phase::PostRender`, after this frame's compute dispatches and
    /// rendering. No GPU call runs inside this method.
    ///
    /// Both Rust `AsyncGpuReadback::request_texture` and C#
    /// `AsyncGpuReadback.Request(RuntimeRenderTexture)` queue on `TextureReadbackQueue`,
    /// so both read the picture of the frame in which they were requested.
    ///
    /// A render texture that nothing has drawn to yet gets its GPU target
    /// allocated when the host submits the copy. A dead handle fails the
    /// request.
    pub fn request_texture(
        ctx: &mut ScriptCtx<'_>,
        source: &RuntimeRenderTexture,
    ) -> Result<GpuReadbackRequest, ComputeBufferError> {
        let mut queue = ctx
            .resource_mut::<TextureReadbackQueue>()
            .ok_or(ComputeBufferError::MissingResource("TextureReadbackQueue"))?;
        Ok(queue.enqueue(runtime_render_texture_handle(source)))
    }
}

#[cfg(test)]
#[path = "tests/async_gpu_readback.rs"]
mod tests;
