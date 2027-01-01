use acacia_ecs::{Resource, World};
use acacia_gpu::api::Texture;
use acacia_gpu::{GpuDevice, ReadbackError, ReadbackHandle, ReadbackRegistry, ReadbackStatus, TextureStore};
use acacia_rhi::{TextureFormat, TextureUsages};

use crate::frame_target::FrameTarget;

/// Screen captures scripts asked for: pending [`ReadbackRegistry`] requests
/// that the next frame rendered to the screen fulfils with a copy of itself.
///
/// [`crate::drive_render_pipeline`] fulfils them once it has rendered a
/// [`FrameTarget`] that [shows the screen](FrameTarget::shows_screen): each
/// request gets a copy of the target's texture, encoded and submitted before
/// the host presents it, and reads back tight top-to-bottom RGBA8 rows of
/// the size [`ReadbackRegistry::image_size`] gives. A request made before a
/// frame renders is fulfilled by that frame. A frame that fails, or renders
/// a target that does not show the screen, leaves the requests waiting.
///
/// A target that cannot be copied, because its texture lacks COPY_SRC, is
/// multisampled, or is not Rgba8Unorm, Rgba8UnormSrgb, Bgra8Unorm or
/// Bgra8UnormSrgb, leaves its requests waiting for one more screen frame, so
/// a host can make its next target copyable, as acacia-winit does with its
/// primary window surface. A request that meets a second target that cannot
/// be copied fails with [`ReadbackStatus::Error`].
#[derive(Default)]
pub struct ScreenCaptureRequests {
    waiting: Vec<WaitingCapture>,
}

struct WaitingCapture {
    handle: ReadbackHandle,
    /// Whether the request already met a target that could not be copied.
    deferred: bool,
}

impl Resource for ScreenCaptureRequests {}

impl ScreenCaptureRequests {
    /// Ask for a capture of the next frame rendered to the screen, as a
    /// pending request of `readbacks`.
    pub fn request(&mut self, readbacks: &mut ReadbackRegistry) -> ReadbackHandle {
        let handle = readbacks.request_pending();
        self.enqueue(handle);
        handle
    }

    /// Queue a pending readback handle allocated from [`ReadbackRegistry`] to
    /// be fulfilled by the next screen frame.
    pub fn enqueue(&mut self, handle: ReadbackHandle) {
        self.waiting.push(WaitingCapture {
            handle,
            deferred: false,
        });
    }

    /// Whether a capture waits for a frame, so a host should render one it
    /// can copy.
    pub fn is_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }
}

/// Install [`ScreenCaptureRequests`] and the [`ReadbackRegistry`] its
/// requests live in, keeping either one already installed.
pub(crate) fn install_screen_capture(world: &mut World) {
    if world.get_resource::<ScreenCaptureRequests>().is_none() {
        world.insert_resource(ScreenCaptureRequests::default());
    }
    if world.get_resource::<ReadbackRegistry>().is_none() {
        world.insert_resource(ReadbackRegistry::new());
    }
}

/// Fulfil the waiting screen captures with `target`, which a frame has just
/// rendered.
pub(crate) fn capture_screen(world: &mut World, target: &FrameTarget) {
    if !target.shows_screen() || target.render_result().is_err() {
        return;
    }
    let Some(mut requests) = world.remove_resource::<ScreenCaptureRequests>() else {
        return;
    };
    if let Some(mut readbacks) = world.remove_resource::<ReadbackRegistry>() {
        readbacks.drain_dropped();
        // Released and finished requests have nothing left to capture.
        requests
            .waiting
            .retain(|capture| readbacks.status(capture.handle) == Some(ReadbackStatus::Pending));
        if requests.is_waiting() {
            fulfil(world, target, &mut requests.waiting, &mut readbacks);
        }
        world.insert_resource(readbacks);
    }
    world.insert_resource(requests);
}

fn fulfil(world: &World, target: &FrameTarget, waiting: &mut Vec<WaitingCapture>, readbacks: &mut ReadbackRegistry) {
    let gpu = world.get_resource::<GpuDevice>();
    let textures = world.get_resource::<TextureStore>();
    let source = match (&gpu, &textures) {
        (Some(gpu), Some(textures)) => copy_source(target, textures).map(|source| (gpu, source)),
        _ => None,
    };
    let Some((gpu, (texture, size, bgra))) = source else {
        waiting.retain_mut(|capture| {
            if capture.deferred {
                readbacks.fail(capture.handle, ReadbackError::ScreenNotCopyable);
            }
            !std::mem::replace(&mut capture.deferred, true)
        });
        return;
    };
    for capture in waiting.drain(..) {
        readbacks.attach_texture(capture.handle, gpu, texture, size, bgra);
    }
}

/// The texture of `target`, its size and whether it is BGRA8, when a capture
/// can copy it out as RGBA8 rows. `textures` records the real usage of every
/// texture, created or imported, so a window surface configured without
/// COPY_SRC is not copied.
fn copy_source<'a>(target: &FrameTarget, textures: &'a TextureStore) -> Option<(&'a Texture, (u32, u32), bool)> {
    let handle = target.texture;
    let copyable =
        textures.usage(handle).ok()?.contains(TextureUsages::COPY_SRC) && textures.sample_count(handle).ok()? == 1;
    let bgra = match textures.format(handle).ok()? {
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => false,
        TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb => true,
        _ => return None,
    };
    let size = textures.size(handle).ok()?;
    copyable.then_some((textures.texture(handle).ok()?, (size.width, size.height), bgra))
}

/// Release readbacks whose script owners or finalizers dropped without calling
/// `release`, and prune any cancelled or already-released waiting screen
/// capture entries without touching resource change ticks when idle.
pub fn drain_dropped_readbacks_system(world: &mut World) {
    let has_dropped = world
        .get_resource::<ReadbackRegistry>()
        .is_some_and(|readbacks| !readbacks.dropped_handles().is_empty());
    if has_dropped && let Some(mut readbacks) = world.get_resource_mut::<ReadbackRegistry>() {
        readbacks.drain_dropped();
    }
    let has_stale_capture = match (
        world.get_resource::<ScreenCaptureRequests>(),
        world.get_resource::<ReadbackRegistry>(),
    ) {
        (Some(requests), Some(readbacks)) => requests
            .waiting
            .iter()
            .any(|capture| readbacks.status(capture.handle) != Some(ReadbackStatus::Pending)),
        _ => false,
    };
    if has_stale_capture {
        world.resource_scope::<ScreenCaptureRequests, _>(|world, mut requests| {
            if let Some(readbacks) = world.get_resource::<ReadbackRegistry>() {
                requests
                    .waiting
                    .retain(|capture| readbacks.status(capture.handle) == Some(ReadbackStatus::Pending));
            }
        });
    }
}

#[cfg(test)]
#[path = "tests/screen_capture/mod.rs"]
mod tests;
