use std::task::Poll;

use acacia_core::WindowId as AcaciaWindowId;
use acacia_gpu::TextureStore;
use acacia_gpu::surface::Surface;
use acacia_render::{FrameTarget, FrameTargetKind, ScreenCaptureRequests};
use acacia_rhi::{Extent3d, TextureUsages};
use acacia_window::PRIMARY_WINDOW_ID;

use super::AcaciaApp;
use super::frame::WindowFrame;
use super::surface_work::SurfaceWork;

pub(super) trait FrameSource {
    type Frame;

    fn requested_windows(&self) -> Vec<AcaciaWindowId>;
    fn acquire_one(&mut self, id: AcaciaWindowId) -> Option<Self::Frame>;
}

pub(super) fn acquire<S: FrameSource>(source: &mut S) -> Vec<S::Frame> {
    let ids = source.requested_windows();
    let mut frames = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(frame) = source.acquire_one(id) {
            frames.push(frame);
        }
    }
    frames
}

fn requested_windows(
    ids: impl Iterator<Item = AcaciaWindowId>,
    work: &std::collections::BTreeMap<AcaciaWindowId, SurfaceWork>,
) -> Vec<AcaciaWindowId> {
    ids.filter(|id| work.get(id).is_some_and(SurfaceWork::runnable))
        .collect()
}

impl FrameSource for AcaciaApp {
    type Frame = WindowFrame;

    fn requested_windows(&self) -> Vec<AcaciaWindowId> {
        requested_windows(self.surfaces.keys().copied(), &self.surface_work)
    }

    fn acquire_one(&mut self, id: AcaciaWindowId) -> Option<WindowFrame> {
        let capture_waiting = self
            .app
            .world
            .get_resource::<ScreenCaptureRequests>()
            .is_some_and(|requests| requests.is_waiting());
        let surface = self.surfaces.get_mut(&id)?;
        if widens_for_capture(id, capture_waiting, surface.usage(), surface.supported_usage())
            && let Err(err) = surface.add_usage(TextureUsages::COPY_SRC)
        {
            eprintln!("failed to make window {} capturable: {err}", id.value());
        }
        let waker = self.surface_waker(id);
        let surface = self.surfaces.get(&id)?;
        let format = surface.format();
        let frame = match surface.acquire(&waker) {
            Ok(Poll::Ready(frame)) => frame,
            Ok(Poll::Pending) => {
                self.surface_work.entry(id).or_default().waiting = true;
                return None;
            }
            Err(err) => {
                eprintln!("failed to acquire surface frame for window {}: {err}", id.value());
                self.recover_surface(id, &err);
                return None;
            }
        };
        self.surface_work.entry(id).or_default().waiting = false;
        // The acquired image owns the configured extent, including while a
        // native resize is still queued.
        let extent = frame.texture.size();
        let width = extent.width.max(1);
        let height = extent.height.max(1);
        let Some(mut textures) = self.app.world.get_resource_mut::<TextureStore>() else {
            if let Err(err) = Surface::present(frame) {
                eprintln!("failed to present surface frame for window {}: {err}", id.value());
            } else {
                self.complete_window_present(id);
            }
            return None;
        };
        let texture = textures.import_external(
            &frame.texture,
            format,
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            1,
        );
        #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
        let read_back = self.capture.as_ref().is_some_and(|capture| capture.needs_readback());
        #[cfg(not(all(not(target_arch = "wasm32"), feature = "frame-capture")))]
        let read_back = false;
        if presents_with_submission(id, capture_waiting, read_back) {
            frame.schedule_present_with_submission();
        }
        Some(WindowFrame {
            id,
            frame,
            target: window_target(
                id,
                FrameTarget::imported(FrameTargetKind::Swapchain, texture, width, height, format),
            ),
        })
    }
}

/// Whether the surface of a window must be reconfigured to carry COPY_SRC
/// before its next frame: only the primary window's, only while a screen
/// capture waits for a frame, and only when the surface supports it. A
/// surface that cannot carry it gives frames the capture cannot copy, which
/// fails the capture. The usage stays once added, since a game that captured
/// once likely captures again.
fn widens_for_capture(
    id: AcaciaWindowId,
    capture_waiting: bool,
    configured: TextureUsages,
    supported: TextureUsages,
) -> bool {
    id == PRIMARY_WINDOW_ID
        && capture_waiting
        && !configured.contains(TextureUsages::COPY_SRC)
        && supported.contains(TextureUsages::COPY_SRC)
}

/// Whether a window frame may present with the first submission that draws
/// it. The primary window's frame waits for its explicit present when
/// something copies it after the frame graph draws it, a waiting screen
/// capture or the headless frame capture's read back, since a presented
/// texture cannot be copied.
fn presents_with_submission(id: AcaciaWindowId, capture_waiting: bool, read_back: bool) -> bool {
    id != PRIMARY_WINDOW_ID || !(capture_waiting || read_back)
}

/// The frame target of a window's swapchain image. Only the primary
/// window's shows the game's screen, the frame a screen capture copies.
fn window_target(id: AcaciaWindowId, target: FrameTarget) -> FrameTarget {
    if id == PRIMARY_WINDOW_ID {
        target
    } else {
        target.off_screen()
    }
}

#[cfg(test)]
#[path = "../tests/event_loop/acquisition.rs"]
mod tests;
