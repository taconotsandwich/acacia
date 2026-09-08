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
fn web_now() -> Option<f64> {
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
mod tests {
    use super::*;

    #[test]
    fn on_demand_update_is_consumed_once_while_render_waits_for_readiness() {
        use acacia_app::{FrameDemand, FrameExecution, FrameRenderMode, FrameUpdateMode};
        use acacia_window::{WindowId, PRIMARY_WINDOW_ID};
        let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
        let mut windows = std::collections::BTreeMap::from([
            (PRIMARY_WINDOW_ID, SurfaceWork::default()),
            (WindowId(1), SurfaceWork::default()),
        ]);
        assert_eq!(
            select_work(demand.take_work(), &mut windows),
            Some(FrameExecution::UpdateAndRender)
        );
        windows.get_mut(&PRIMARY_WINDOW_ID).unwrap().waiting = true;
        assert_eq!(select_work(demand.take_work(), &mut windows), None);
        assert!(windows[&WindowId(1)].runnable());
        windows.get_mut(&WindowId(1)).unwrap().presented();
        demand.request_update();
        assert_eq!(
            select_work(demand.take_work(), &mut windows),
            Some(FrameExecution::UpdateOnly)
        );
        assert_eq!(select_work(demand.take_work(), &mut windows), None);
        windows.get_mut(&PRIMARY_WINDOW_ID).unwrap().waiting = false;
        assert_eq!(
            select_work(demand.take_work(), &mut windows),
            Some(FrameExecution::RenderOnly)
        );
        windows.get_mut(&PRIMARY_WINDOW_ID).unwrap().presented();
        assert_eq!(select_work(demand.take_work(), &mut windows), None);
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn repeated_demand_and_resize_preserve_stall_age_until_presented() {
        let mut work = SurfaceWork::default();
        assert_eq!(work.wait_seconds(), 0.0);
        work.request();
        let start = std::time::Instant::now() - std::time::Duration::from_secs(1);
        work.requested_at = Some(start);
        work.request();
        work.reconfigured();
        assert_eq!(work.requested_at, Some(start));
        assert!(work.wait_seconds() >= 1.0);
        work.presented();
        assert_eq!(work.wait_seconds(), 0.0);
        assert!(!work.runnable());
    }

    #[test]
    fn pending_and_unavailable_windows_keep_independent_demand() {
        let mut left = SurfaceWork {
            requested: true,
            waiting: true,
            ..Default::default()
        };
        let mut right = SurfaceWork {
            requested: true,
            ..Default::default()
        };
        assert!(!left.runnable());
        assert!(right.runnable());
        right.requested = false;
        left.occluded = true;
        left.waiting = false;
        assert!(!left.runnable());
        left.minimized = true;
        left.occluded = false;
        assert!(!left.runnable());
        left.minimized = false;
        assert!(left.runnable());
        assert!(!right.runnable());
    }

    #[test]
    fn resize_repolls_but_suspend_still_prevents_rendering() {
        let mut work = SurfaceWork {
            waiting: true,
            suspended: true,
            ..Default::default()
        };
        work.reconfigured();
        assert!(!work.runnable());
        work.suspended = false;
        assert!(work.runnable());
    }
}
