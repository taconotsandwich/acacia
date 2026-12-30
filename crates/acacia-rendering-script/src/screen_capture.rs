use acacia_gpu::{
    DroppedHandles, ReadbackEntry, ReadbackHandle, ReadbackRegistry, ReadbackStatus, RuntimeTextureRegistry,
    TextureFormat,
};
use acacia_render::ScreenCaptureRequests;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

use crate::{RuntimeTexture, ScreenCaptureError};

/// Captures of the game's screen, read back to the CPU without waiting, the
/// twin of C# `ScreenCapture`.
///
/// A declared-access script declares `call_write(ScreenCapture)` to enqueue a
/// screen capture.
pub struct ScreenCapture;

impl CallAccess for ScreenCapture {
    const READ: &'static [LayoutClaim] = &[];
    const WRITE: &'static [LayoutClaim] = &[
        layout_claim::<ScreenCaptureRequests>("ScreenCaptureRequests", CLAIM_AXIS_RESOURCE_WRITE),
        layout_claim::<ReadbackRegistry>("ReadbackRegistry", CLAIM_AXIS_RESOURCE_WRITE),
    ];
}

impl ScreenCapture {
    /// Ask for a capture of the next frame rendered to the screen. Check
    /// [`ScreenCaptureRequest::done`] on later frames, then read the pixels.
    pub fn request(ctx: &mut ScriptCtx<'_>) -> Result<ScreenCaptureRequest, ScreenCaptureError> {
        let (handle, dropped) = {
            let mut readbacks = ctx
                .resource_mut::<ReadbackRegistry>()
                .ok_or(ScreenCaptureError::MissingResource("ReadbackRegistry"))?;
            (readbacks.request_pending(), readbacks.dropped_handles())
        };
        let Some(mut requests) = ctx.resource_mut::<ScreenCaptureRequests>() else {
            if let Some(mut readbacks) = ctx.resource_mut::<ReadbackRegistry>() {
                readbacks.release(handle);
            }
            return Err(ScreenCaptureError::MissingResource("ScreenCaptureRequests"));
        };
        requests.enqueue(handle);
        Ok(ScreenCaptureRequest {
            handle,
            released: false,
            dropped,
        })
    }
}

/// A screen capture in flight, the twin of C# `ScreenCaptureRequest`. Its
/// pixels are RGBA8, four bytes a pixel, the top row first.
///
/// Dropping the request without calling [`Self::release`] pushes its handle
/// onto `ReadbackRegistry`'s dropped list, and the host releases it before
/// taking the next capture and in `PostRender`.
///
/// A declared-access script declares `call_read(ScreenCaptureRequest)` to
/// read dimensions and pixels, and `call_write(ScreenCaptureRequest)` to poll,
/// convert to a [`RuntimeTexture`] or release it.
pub struct ScreenCaptureRequest {
    handle: ReadbackHandle,
    released: bool,
    dropped: DroppedHandles<ReadbackEntry>,
}

impl CallAccess for ScreenCaptureRequest {
    const READ: &'static [LayoutClaim] = &[layout_claim::<ReadbackRegistry>(
        "ReadbackRegistry",
        CLAIM_AXIS_RESOURCE_READ,
    )];
    const WRITE: &'static [LayoutClaim] = &[
        layout_claim::<ReadbackRegistry>("ReadbackRegistry", CLAIM_AXIS_RESOURCE_WRITE),
        layout_claim::<RuntimeTextureRegistry>("RuntimeTextureRegistry", CLAIM_AXIS_RESOURCE_WRITE),
    ];
}

impl ScreenCaptureRequest {
    /// Whether the capture has finished and its pixels can be read.
    pub fn done(&self, ctx: &mut ScriptCtx<'_>) -> Result<bool, ScreenCaptureError> {
        if self.released {
            return Ok(false);
        }
        Ok(self.poll_status(ctx)? == ReadbackStatus::Done)
    }

    /// Whether the capture failed, as it does when the screen's frames cannot
    /// be copied.
    pub fn has_error(&self, ctx: &mut ScriptCtx<'_>) -> Result<bool, ScreenCaptureError> {
        if self.released {
            return Ok(false);
        }
        Ok(self.poll_status(ctx)? == ReadbackStatus::Error)
    }

    /// The width of the captured frame in pixels, known once a frame has taken
    /// the capture.
    pub fn width(&self, ctx: &ScriptCtx<'_>) -> Result<u32, ScreenCaptureError> {
        Ok(self.size(ctx)?.0)
    }

    /// The height of the captured frame in pixels, known once a frame has taken
    /// the capture.
    pub fn height(&self, ctx: &ScriptCtx<'_>) -> Result<u32, ScreenCaptureError> {
        Ok(self.size(ctx)?.1)
    }

    /// The captured pixels as tightly packed RGBA8 rows, top row first.
    pub fn get_pixels(&self, ctx: &ScriptCtx<'_>) -> Result<Vec<u8>, ScreenCaptureError> {
        self.ensure_not_released()?;
        let readbacks = ctx
            .resource::<ReadbackRegistry>()
            .ok_or(ScreenCaptureError::MissingResource("ReadbackRegistry"))?;
        if readbacks.status(self.handle).is_none() {
            return Err(ScreenCaptureError::InvalidHandle);
        }
        readbacks
            .get_data(self.handle)
            .map(<[u8]>::to_vec)
            .ok_or(ScreenCaptureError::NotReady)
    }

    /// The captured frame as a new RGBA8 sRGB [`RuntimeTexture`], marked dirty
    /// for upload to the GPU. The caller owns the texture.
    pub fn to_texture(&self, ctx: &mut ScriptCtx<'_>) -> Result<RuntimeTexture, ScreenCaptureError> {
        self.ensure_not_released()?;
        let (width, height, pixels) = {
            let readbacks = ctx
                .resource::<ReadbackRegistry>()
                .ok_or(ScreenCaptureError::MissingResource("ReadbackRegistry"))?;
            if readbacks.status(self.handle).is_none() {
                return Err(ScreenCaptureError::InvalidHandle);
            }
            let data = readbacks.get_data(self.handle).ok_or(ScreenCaptureError::NotReady)?;
            let (width, height) = readbacks.image_size(self.handle).ok_or(ScreenCaptureError::NotReady)?;
            (width, height, data.to_vec())
        };
        let texture = RuntimeTexture::new(ctx, width, height, TextureFormat::Rgba8UnormSrgb)?;
        texture.set_pixels(ctx, &pixels)?;
        texture.apply(ctx)?;
        Ok(texture)
    }

    /// Release the capture, freeing its pixels. Calling release more than once
    /// is a no-op.
    pub fn release(&mut self, ctx: &mut ScriptCtx<'_>) -> Result<(), ScreenCaptureError> {
        if self.released {
            return Ok(());
        }
        let mut readbacks = ctx
            .resource_mut::<ReadbackRegistry>()
            .ok_or(ScreenCaptureError::MissingResource("ReadbackRegistry"))?;
        let removed = readbacks.release(self.handle);
        self.released = true;
        if removed {
            Ok(())
        } else {
            Err(ScreenCaptureError::InvalidHandle)
        }
    }

    fn poll_status(&self, ctx: &mut ScriptCtx<'_>) -> Result<ReadbackStatus, ScreenCaptureError> {
        let mut readbacks = ctx
            .resource_mut::<ReadbackRegistry>()
            .ok_or(ScreenCaptureError::MissingResource("ReadbackRegistry"))?;
        readbacks
            .poll(self.handle, None)
            .ok_or(ScreenCaptureError::InvalidHandle)
    }

    fn size(&self, ctx: &ScriptCtx<'_>) -> Result<(u32, u32), ScreenCaptureError> {
        self.ensure_not_released()?;
        let readbacks = ctx
            .resource::<ReadbackRegistry>()
            .ok_or(ScreenCaptureError::MissingResource("ReadbackRegistry"))?;
        if readbacks.status(self.handle).is_none() {
            return Err(ScreenCaptureError::InvalidHandle);
        }
        readbacks.image_size(self.handle).ok_or(ScreenCaptureError::NotReady)
    }

    fn ensure_not_released(&self) -> Result<(), ScreenCaptureError> {
        if self.released {
            Err(ScreenCaptureError::AlreadyReleased)
        } else {
            Ok(())
        }
    }
}

impl Drop for ScreenCaptureRequest {
    fn drop(&mut self) {
        if !self.released {
            self.dropped.push(self.handle);
        }
    }
}

#[cfg(test)]
#[path = "tests/screen_capture.rs"]
mod tests;
