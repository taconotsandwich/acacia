/// Render demand survives a consumed global frame request until this window
/// actually renders. Availability never discards that demand; a surface that
/// keeps failing to give a frame does (see [`SurfaceWork::acquire_failed`]).
#[derive(Debug, Default)]
pub(super) struct SurfaceWork {
    pub requested: bool,
    pub waiting: bool,
    pub occluded: bool,
    pub minimized: bool,
    pub suspended: bool,
    pub content_ready: bool,
    pub has_presented: bool,
    /// Reconfiguration must be followed by an update before drawing again.
    needs_update: bool,
    /// The current demand is the one retry a failed acquire asked for.
    retrying: bool,
    #[cfg(not(target_arch = "wasm32"))]
    requested_at: Option<std::time::Instant>,
    #[cfg(target_arch = "wasm32")]
    requested_at: Option<f64>,
}

/// How a window's surface is brought back after it gave no frame, after
/// wgpu's handling of each acquire result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SurfaceRecovery {
    /// Out of date: configure the surface again for the window's size.
    Reconfigure,
    /// Lost: create the surface again from its window, then configure it.
    Recreate,
    /// Timed out, occluded or failed otherwise: keep the surface and try
    /// again on a later frame.
    Retry,
}

impl SurfaceRecovery {
    pub fn for_issue(issue: Option<acacia_rhi::SurfaceIssue>) -> Self {
        match issue {
            Some(acacia_rhi::SurfaceIssue::Outdated) => Self::Reconfigure,
            Some(acacia_rhi::SurfaceIssue::Lost) => Self::Recreate,
            _ => Self::Retry,
        }
    }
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
        self.has_presented = true;
        self.drop_demand();
    }

    /// The window's surface gave no frame. The demand stays for one more
    /// frame, which draws once the surface is recovered; if that retry fails
    /// too, the demand is dropped, so an error that persists waits for new
    /// work instead of keeping the loop drawing.
    pub fn acquire_failed(&mut self) {
        if self.retrying {
            self.drop_demand();
        } else {
            self.retrying = true;
        }
    }

    /// The window's surface was lost and could not be created again, so
    /// nothing can draw: the demand waits for new work.
    pub fn surface_gone(&mut self) {
        self.drop_demand();
    }

    fn drop_demand(&mut self) {
        self.requested = false;
        self.requested_at = None;
        self.retrying = false;
    }

    pub fn wait_seconds(&self) -> f64 {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.requested_at.map_or(0.0, |start| start.elapsed().as_secs_f64())
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.requested_at
                .zip(web_now())
                .map_or(0.0, |(start, now)| (now - start).max(0.0))
        }
    }
    pub fn runnable(&self) -> bool {
        self.requested
            && (self.has_presented || self.content_ready)
            && self.available()
            && !self.waiting
            && !self.needs_update
    }

    pub fn available(&self) -> bool {
        !self.occluded && !self.minimized && !self.suspended
    }

    pub fn reconfigured(&mut self) {
        self.waiting = false;
        self.needs_update = true;
        self.request();
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn web_now() -> Option<f64> {
    web_sys::window()?.performance().map(|clock| clock.now() / 1000.0)
}

pub(super) fn refresh_content_readiness(
    world: &acacia_ecs::World,
    windows: &mut std::collections::BTreeMap<acacia_core::WindowId, SurfaceWork>,
) {
    use acacia_window::{PRIMARY_WINDOW_ID, WindowPreparation};

    let preparation = world.get_resource::<WindowPreparation>();
    for (id, work) in windows {
        if work.has_presented {
            continue;
        }
        work.content_ready = preparation.as_ref().is_none_or(|pending| pending.is_ready(world, *id));
        // Every secondary is deliberately hidden until its first present,
        // including owners that need no deferred content preparation.
        let hidden = *id != PRIMARY_WINDOW_ID || preparation.as_ref().is_some_and(|pending| pending.contains(*id));
        if work.content_ready && hidden {
            work.occluded = false;
        }
    }
}

/// Ask for each window of `asked`, the numbers of windows whose content
/// changed. A number whose window has gone asks for nothing.
///
/// Cameras draw on the first window of a frame, so a world that `draws_scene`
/// draws its windows together: one left out would hand its scene to another.
pub(super) fn request_windows(
    asked: &std::collections::BTreeSet<u64>,
    draws_scene: bool,
    windows: &mut std::collections::BTreeMap<acacia_core::WindowId, SurfaceWork>,
) {
    let together = draws_scene && windows.keys().any(|id| asked.contains(&id.value()));
    for (id, state) in windows {
        if together || asked.contains(&id.value()) {
            state.request();
        }
    }
}

/// Whether the cameras of `world` draw again for `work`: once an event was
/// `reported`, or once a deadline fell due. What a camera draws has no mark
/// that says either changed it.
pub(super) fn redraws_scene(work: acacia_app::FrameWork, reported: bool, world: &acacia_ecs::World) -> bool {
    (reported || work.timed) && acacia_render::draws_scene(world)
}

pub(super) fn select_work(
    mut work: acacia_app::FrameWork,
    windows: &mut std::collections::BTreeMap<acacia_core::WindowId, SurfaceWork>,
) -> Option<acacia_app::FrameExecution> {
    if work.update {
        for state in windows.values_mut() {
            state.needs_update = false;
        }
    }
    if work.render {
        for state in windows.values_mut() {
            state.request();
        }
    }
    work.render = windows.values().any(SurfaceWork::runnable);
    super::execution_for_work(work)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct SurfaceWake {
    pub proxy: winit::event_loop::EventLoopProxy<super::AcaciaEvent>,
    pub id: acacia_core::WindowId,
}

#[cfg(not(target_arch = "wasm32"))]
impl std::task::Wake for SurfaceWake {
    fn wake(self: std::sync::Arc<Self>) {
        let _ = self.proxy.send_event(super::AcaciaEvent::SurfaceReady(self.id));
    }
}

#[cfg(test)]
#[path = "../tests/event_loop/surface_work/mod.rs"]
mod tests;
