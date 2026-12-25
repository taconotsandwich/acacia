use acacia_gpu::{ComputeBufferEntry, ComputeBufferHandle, ComputeBufferRegistry, ComputeBufferType, DroppedHandles};
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

use crate::ComputeBufferError;

/// A GPU storage buffer for compute shaders, the twin of C# `ComputeBuffer`.
///
/// It lives in the world's `ComputeBufferRegistry`, reached by name through
/// the script context, so it works the same from the host and from a plugin
/// image. Dropping it hands its handle to the registry's dropped list, and
/// `GpuComputePlugin` destroys the buffer after the frame's dispatches.
///
/// A declared-access script declares `call_write(ComputeBuffer)` to create
/// buffers and set their data: [`CallAccess`] says what those calls reach.
pub struct ComputeBuffer {
    handle: ComputeBufferHandle,
    count: u32,
    stride: u32,
    buffer_type: ComputeBufferType,
    dropped: DroppedHandles<ComputeBufferEntry>,
}

impl CallAccess for ComputeBuffer {
    const READ: &'static [LayoutClaim] = &[];
    const WRITE: &'static [LayoutClaim] = &[layout_claim::<ComputeBufferRegistry>(
        "ComputeBufferRegistry",
        CLAIM_AXIS_RESOURCE_WRITE,
    )];
}

impl ComputeBuffer {
    /// Create a zeroed buffer of `count` elements of `stride` bytes each.
    pub fn new(
        ctx: &mut ScriptCtx<'_>,
        count: u32,
        stride: u32,
        buffer_type: ComputeBufferType,
    ) -> Result<Self, ComputeBufferError> {
        let mut registry = ctx
            .resource_mut::<ComputeBufferRegistry>()
            .ok_or(ComputeBufferError::MissingResource("ComputeBufferRegistry"))?;
        let handle = registry
            .create(count, stride, buffer_type)
            .ok_or(ComputeBufferError::InvalidSize)?;
        Ok(Self {
            handle,
            count,
            stride,
            buffer_type,
            dropped: registry.dropped_handles(),
        })
    }

    /// The number of elements.
    pub fn count(&self) -> u32 {
        self.count
    }

    /// The bytes per element.
    pub fn stride(&self) -> u32 {
        self.stride
    }

    /// The size of the buffer in bytes: [`Self::count`] times [`Self::stride`].
    pub fn byte_length(&self) -> usize {
        self.count as usize * self.stride as usize
    }

    /// How the GPU may use the buffer.
    pub fn buffer_type(&self) -> ComputeBufferType {
        self.buffer_type
    }

    /// Replace the buffer's contents with `data`, which must be
    /// [`Self::byte_length`] bytes. The GPU copy follows before the next
    /// dispatch that reads the buffer.
    pub fn set_data(&self, ctx: &mut ScriptCtx<'_>, data: &[u8]) -> Result<(), ComputeBufferError> {
        let mut registry = ctx
            .resource_mut::<ComputeBufferRegistry>()
            .ok_or(ComputeBufferError::MissingResource("ComputeBufferRegistry"))?;
        if registry.set_data(self.handle, data) {
            Ok(())
        } else {
            Err(ComputeBufferError::DataRejected)
        }
    }

    pub(crate) fn handle(&self) -> ComputeBufferHandle {
        self.handle
    }
}

impl Drop for ComputeBuffer {
    fn drop(&mut self) {
        self.dropped.push(self.handle);
    }
}

#[cfg(test)]
#[path = "tests/compute_buffer.rs"]
mod tests;
