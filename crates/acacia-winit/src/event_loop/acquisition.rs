#[cfg(any(test, all(not(target_arch = "wasm32"), feature = "frame-capture")))]
use super::PRIMARY_WINDOW_ID;
use super::{
    AcaciaApp, AcaciaWindowId, Extent3d, FrameTarget, FrameTargetKind, Poll, Surface, SurfaceWork,
    TextureStore, WindowFrame,
};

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
                eprintln!("failed to acquire surface frame for window {}: {err}", id.0);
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
        let Some(textures) = self.app.world.get_resource_mut::<TextureStore>() else {
            if let Err(err) = Surface::present(frame) {
                eprintln!("failed to present surface frame for window {}: {err}", id.0);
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
        #[cfg(not(all(not(target_arch = "wasm32"), feature = "frame-capture")))]
        frame.schedule_present_with_submission();
        #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
        if id != PRIMARY_WINDOW_ID
            || self
                .capture
                .as_ref()
                .is_none_or(|capture| !capture.needs_readback())
        {
            frame.schedule_present_with_submission();
        }
        Some(WindowFrame {
            id,
            frame,
            target: FrameTarget::imported(
                FrameTargetKind::Swapchain,
                texture,
                width,
                height,
                format,
            ),
        })
    }
}

#[cfg(test)]
#[path = "../tests/event_loop/acquisition.rs"]
mod tests;
