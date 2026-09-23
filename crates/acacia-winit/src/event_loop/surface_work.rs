/// Render demand survives a consumed global frame request until this window
/// actually renders. Availability never discards that demand.
#[derive(Debug, Default)]
pub(super) struct SurfaceWork {
    pub requested: bool,
    pub waiting: bool,
    pub occluded: bool,
    pub minimized: bool,
    pub suspended: bool,
    #[cfg(not(target_arch = "wasm32"))]
    requested_at: Option<std::time::Instant>,
    #[cfg(target_arch = "wasm32")]
    requested_at: Option<f64>,
}

impl SurfaceWork {
    pub fn request(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if !self.requested {
            self.requested_at = Some(std::time::Instant::now());
        }
        #[cfg(target_arch = "wasm32")]
        if !self.requested {
            self.requested_at = web_now();
        }
        self.requested = true;
    }

    pub fn presented(&mut self) {
        self.requested = false;
        self.requested_at = None;
    }

    pub fn wait_seconds(&self) -> f64 {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.requested_at
                .map_or(0.0, |start| start.elapsed().as_secs_f64())
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.requested_at
                .zip(web_now())
                .map_or(0.0, |(start, now)| (now - start).max(0.0))
        }
    }
    pub fn runnable(&self) -> bool {
        self.requested && self.available() && !self.waiting
    }

    pub fn available(&self) -> bool {
        !self.occluded && !self.minimized && !self.suspended
    }

    pub fn reconfigured(&mut self) {
        self.waiting = false;
        self.request();
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn web_now() -> Option<f64> {
    web_sys::window()?
        .performance()
        .map(|clock| clock.now() / 1000.0)
}

pub(super) fn select_work(
    mut work: acacia_app::FrameWork,
    windows: &mut std::collections::BTreeMap<acacia_window::WindowId, SurfaceWork>,
) -> Option<acacia_app::FrameExecution> {
    if work.render {
        for state in windows.values_mut() {
            state.request();
        }
    }
    work.render = windows
        .get(&acacia_window::PRIMARY_WINDOW_ID)
        .is_some_and(SurfaceWork::runnable);
    super::execution_for_work(work)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct SurfaceWake {
    pub proxy: winit::event_loop::EventLoopProxy<super::AcaciaEvent>,
    pub id: acacia_window::WindowId,
}

#[cfg(not(target_arch = "wasm32"))]
impl std::task::Wake for SurfaceWake {
    fn wake(self: std::sync::Arc<Self>) {
        let _ = self
            .proxy
            .send_event(super::AcaciaEvent::SurfaceReady(self.id));
    }
}

#[cfg(test)]
#[path = "../tests/event_loop/surface_work/mod.rs"]
mod tests;
