use acacia_gpu::{
    DroppedHandles, ReadbackEntry, ReadbackError, ReadbackHandle, ReadbackRegistry, ReadbackStatus,
    RuntimeTextureRegistry, TextureFormat,
};
use acacia_render::ScreenCaptureRequests;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

use crate::RuntimeTexture;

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
    pub fn request(ctx: &mut ScriptCtx<'_>) -> Result<ScreenCaptureRequest, ReadbackError> {
        let (handle, dropped) = {
            let mut readbacks = ctx
                .resource_mut::<ReadbackRegistry>()
                .ok_or(ReadbackError::ReadbackUnavailable)?;
            (readbacks.request_pending(), readbacks.dropped_handles())
        };
        let Some(mut requests) = ctx.resource_mut::<ScreenCaptureRequests>() else {
            if let Some(mut readbacks) = ctx.resource_mut::<ReadbackRegistry>() {
                readbacks.release(handle);
            }
            return Err(ReadbackError::ReadbackUnavailable);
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
    pub fn done(&self, ctx: &mut ScriptCtx<'_>) -> Result<bool, ReadbackError> {
        if self.released {
            return Ok(false);
        }
        Ok(self.poll_status(ctx)? == ReadbackStatus::Done)
    }

    /// Why the capture failed, or `None` while it is pending and once it is
    /// done. It fails when the screen's frames cannot be copied.
    pub fn error(&self, ctx: &mut ScriptCtx<'_>) -> Result<Option<ReadbackError>, ReadbackError> {
        if self.released {
            return Ok(None);
        }
        Ok(match self.poll_status(ctx)? {
            ReadbackStatus::Failed(error) => Some(error),
            ReadbackStatus::Pending | ReadbackStatus::Done => None,
        })
    }

    /// The width of the captured frame in pixels, known once a frame has taken
    /// the capture.
    pub fn width(&self, ctx: &ScriptCtx<'_>) -> Result<u32, ReadbackError> {
        Ok(self.size(ctx)?.0)
    }

    /// The height of the captured frame in pixels, known once a frame has taken
    /// the capture.
    pub fn height(&self, ctx: &ScriptCtx<'_>) -> Result<u32, ReadbackError> {
        Ok(self.size(ctx)?.1)
    }

    /// The captured pixels as tightly packed RGBA8 rows, top row first. Fails
    /// with [`ReadbackError::NotReady`] while the capture is pending and with
    /// [`Self::error`] once it has failed.
    pub fn get_pixels(&self, ctx: &ScriptCtx<'_>) -> Result<Vec<u8>, ReadbackError> {
        self.ensure_not_released()?;
        let readbacks = ctx
            .resource::<ReadbackRegistry>()
            .ok_or(ReadbackError::ReadbackUnavailable)?;
        readbacks.get_data(self.handle).map(<[u8]>::to_vec)
    }

    /// The captured frame as a new RGBA8 sRGB [`RuntimeTexture`], marked dirty
    /// for upload to the GPU. The caller owns the texture.
    pub fn to_texture(&self, ctx: &mut ScriptCtx<'_>) -> Result<RuntimeTexture, ReadbackError> {
        self.ensure_not_released()?;
        let (width, height, pixels) = {
            let readbacks = ctx
                .resource::<ReadbackRegistry>()
                .ok_or(ReadbackError::ReadbackUnavailable)?;
            let data = readbacks.get_data(self.handle)?;
            let (width, height) = readbacks.image_size(self.handle)?;
            (width, height, data.to_vec())
        };
        let texture = RuntimeTexture::new(ctx, width, height, TextureFormat::Rgba8UnormSrgb)
            .map_err(|_| ReadbackError::TextureNotCreated)?;
        texture
            .set_pixels(ctx, &pixels)
            .and_then(|()| texture.apply(ctx))
            .map_err(|_| ReadbackError::TextureNotCreated)?;
        Ok(texture)
    }

    /// Release the capture, freeing its pixels. Calling release more than once
    /// is a no-op.
    pub fn release(&mut self, ctx: &mut ScriptCtx<'_>) -> Result<(), ReadbackError> {
        if self.released {
            return Ok(());
        }
        let mut readbacks = ctx
            .resource_mut::<ReadbackRegistry>()
            .ok_or(ReadbackError::ReadbackUnavailable)?;
        let removed = readbacks.release(self.handle);
        self.released = true;
        if removed {
            Ok(())
        } else {
            Err(ReadbackError::AlreadyReleased)
        }
    }

    fn poll_status(&self, ctx: &mut ScriptCtx<'_>) -> Result<ReadbackStatus, ReadbackError> {
        let mut readbacks = ctx
            .resource_mut::<ReadbackRegistry>()
            .ok_or(ReadbackError::ReadbackUnavailable)?;
        readbacks.poll(self.handle, None).ok_or(ReadbackError::AlreadyReleased)
    }

    fn size(&self, ctx: &ScriptCtx<'_>) -> Result<(u32, u32), ReadbackError> {
        self.ensure_not_released()?;
        let readbacks = ctx
            .resource::<ReadbackRegistry>()
            .ok_or(ReadbackError::ReadbackUnavailable)?;
        readbacks.image_size(self.handle)
    }

    fn ensure_not_released(&self) -> Result<(), ReadbackError> {
        if self.released {
            Err(ReadbackError::AlreadyReleased)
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
