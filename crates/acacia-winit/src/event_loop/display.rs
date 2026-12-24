//! Which monitor a window is on and which fullscreen it is in: what the app
//! asks, carried out on winit's window, and what the platform then says.
//!
//! A request reaches here already checked against the reported monitors,
//! unless it was made before the first report: a saved choice applied while
//! the startup world attached. Either way the platform has the last word, so
//! what cannot be had falls back to the nearest thing that can, with a
//! warning, and the window's state is written from what winit reads back,
//! never from what was asked.

use acacia_app::WindowMode;
use acacia_window::{MonitorInfo, Monitors, VideoMode, WindowId as AcaciaWindowId, WindowState, Windows};
use winit::dpi::PhysicalPosition;
use winit::monitor::{MonitorHandle, VideoModeHandle};
use winit::window::{Fullscreen, Window};

use super::AcaciaApp;
use super::monitors::video_mode_of;

/// The mode `monitor` is in, among those it lists: the one of its size whose
/// refresh rate is nearest its own, or the fastest of its size when it states
/// no rate. A monitor that lists no mode of its size answers with its largest.
pub(super) fn current_video_mode(monitor: &MonitorInfo) -> Option<VideoMode> {
    monitor
        .video_modes
        .iter()
        .copied()
        .filter(|mode| mode.width == monitor.width && mode.height == monitor.height)
        .min_by_key(|mode| match monitor.refresh_rate_millihertz {
            Some(rate) => mode.refresh_rate_millihertz.abs_diff(rate),
            None => u32::MAX - mode.refresh_rate_millihertz,
        })
        .or_else(|| monitor.video_modes.last().copied())
}

/// Which of a monitor's modes, each with its bit depth, is `wanted` at the
/// greatest depth.
pub(super) fn deepest_mode(modes: &[(VideoMode, u16)], wanted: VideoMode) -> Option<usize> {
    modes
        .iter()
        .enumerate()
        .filter(|(_, (mode, _))| *mode == wanted)
        .max_by_key(|(_, (_, depth))| *depth)
        .map(|(index, _)| index)
}

/// Where a window of `window` size sits when centred on a monitor at
/// `position` of `monitor` size. A window larger than the monitor starts at
/// the monitor's corner, so its title stays in reach.
pub(super) fn centred_on(position: [i32; 2], monitor: [u32; 2], window: [u32; 2]) -> [i32; 2] {
    let offset = |monitor: u32, window: u32| i32::try_from(monitor.saturating_sub(window) / 2).unwrap_or(0);
    [
        position[0].saturating_add(offset(monitor[0], window[0])),
        position[1].saturating_add(offset(monitor[1], window[1])),
    ]
}

/// winit's handle for `wanted` on `monitor`, at the greatest bit depth it
/// lists the mode at.
fn mode_handle(monitor: &MonitorHandle, wanted: VideoMode) -> Option<VideoModeHandle> {
    let mut handles: Vec<VideoModeHandle> = monitor.video_modes().collect();
    let modes: Vec<(VideoMode, u16)> = handles
        .iter()
        .map(|handle| (video_mode_of(handle), handle.bit_depth()))
        .collect();
    deepest_mode(&modes, wanted).map(|index| handles.swap_remove(index))
}

impl AcaciaApp {
    /// What `id` reads of itself this frame: the window list's entry, which
    /// holds what the app last asked and the platform last said.
    fn window_state<T>(&self, id: AcaciaWindowId, read: impl FnOnce(&WindowState) -> T) -> Option<T> {
        let windows = self.app.world.get_resource::<Windows>()?;
        windows.get(id).map(read)
    }

    /// The monitor a request for `window` is about: the one its state names,
    /// which is the one the app chose this frame or the platform last
    /// reported, or else the one winit says it is on now.
    fn target_monitor(&self, id: AcaciaWindowId, window: &Window) -> Option<MonitorHandle> {
        self.window_state(id, |state| state.monitor.clone())
            .flatten()
            .and_then(|name| self.monitors.handle(&name).cloned())
            .or_else(|| window.current_monitor())
    }

    /// The fullscreen that puts a window in exclusive fullscreen on
    /// `monitor`: in `wanted` when the monitor lists it, else in the mode
    /// the monitor is in, else borderless where it lists none at all.
    fn exclusive_or_nearest(&self, monitor: Option<MonitorHandle>, wanted: Option<VideoMode>) -> Fullscreen {
        let exclusive = monitor.as_ref().and_then(|handle| {
            if !self.monitors.platform().exclusive_fullscreen {
                return None;
            }
            let listed = self.monitors.name(handle).and_then(|name| {
                let monitors = self.app.world.get_resource::<Monitors>()?;
                monitors.find(name).cloned()
            });
            let chosen = wanted.and_then(|wanted| mode_handle(handle, wanted));
            if wanted.is_some() && chosen.is_none() {
                tracing::warn!(
                    ?wanted,
                    "the monitor does not list the video mode asked for; it stays in the mode it is in"
                );
            }
            chosen.or_else(|| mode_handle(handle, current_video_mode(listed.as_ref()?)?))
        });
        match exclusive {
            Some(mode) => Fullscreen::Exclusive(mode),
            None => {
                tracing::warn!("the monitor has no exclusive fullscreen; the window goes borderless on it");
                Fullscreen::Borderless(monitor)
            }
        }
    }

    /// The fullscreen a window opens in for `mode`, before any monitor is
    /// known to hold it: exclusive takes the primary monitor, or the first
    /// one listed where the platform names no primary.
    pub(super) fn opening_fullscreen(
        &self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        mode: WindowMode,
    ) -> Option<Fullscreen> {
        match mode {
            WindowMode::Windowed => None,
            WindowMode::Borderless => Some(Fullscreen::Borderless(None)),
            WindowMode::Exclusive => {
                let monitor = event_loop
                    .primary_monitor()
                    .or_else(|| event_loop.available_monitors().next());
                Some(self.exclusive_or_nearest(monitor, None))
            }
        }
    }

    /// Put window `id` in `mode`. Exclusive fullscreen keeps the video mode
    /// the window's state names, which is one the app chose.
    pub(super) fn apply_fullscreen(&mut self, id: AcaciaWindowId, mode: WindowMode) {
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let fullscreen = match mode {
            WindowMode::Windowed => None,
            WindowMode::Borderless => Some(Fullscreen::Borderless(self.target_monitor(id, window))),
            WindowMode::Exclusive => {
                let wanted = self.window_state(id, |state| state.video_mode).flatten();
                Some(self.exclusive_or_nearest(self.target_monitor(id, window), wanted))
            }
        };
        window.set_fullscreen(fullscreen);
        self.read_window_display(id);
    }

    /// Put window `id` in exclusive fullscreen in `mode` on its monitor.
    pub(super) fn apply_video_mode(&mut self, id: AcaciaWindowId, mode: VideoMode) {
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let fullscreen = self.exclusive_or_nearest(self.target_monitor(id, window), Some(mode));
        window.set_fullscreen(Some(fullscreen));
        self.read_window_display(id);
    }

    /// Move window `id` to the monitor listed as `name`. A fullscreen window
    /// covers it, in exclusive fullscreen in the video mode it holds now
    /// where the monitor lists that mode; any other window is centred on it.
    pub(super) fn apply_monitor(&mut self, id: AcaciaWindowId, name: &str) {
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let Some(monitor) = self.monitors.handle(name).cloned() else {
            tracing::warn!(
                window = id.0,
                monitor = name,
                "no monitor has the name; the window stays where it is"
            );
            self.read_window_display(id);
            return;
        };
        match window.fullscreen() {
            Some(Fullscreen::Exclusive(held)) => {
                let fullscreen = self.exclusive_or_nearest(Some(monitor), Some(video_mode_of(&held)));
                window.set_fullscreen(Some(fullscreen));
            }
            Some(Fullscreen::Borderless(_)) => window.set_fullscreen(Some(Fullscreen::Borderless(Some(monitor)))),
            None if self.monitors.platform().positions => {
                let position = monitor.position();
                let (size, outer) = (monitor.size(), window.outer_size());
                let [x, y] = centred_on(
                    [position.x, position.y],
                    [size.width, size.height],
                    [outer.width, outer.height],
                );
                window.set_outer_position(PhysicalPosition::new(x, y));
                // The platform moves the window later, and says so with the
                // move it reports: until then the window is where it was
                // asked to go.
                let name = name.to_string();
                self.update_window_state(id, |state| state.monitor = Some(name.clone()));
                return;
            }
            None => tracing::warn!(
                window = id.0,
                monitor = name,
                "the platform places windows itself; only a fullscreen window can be moved to a monitor"
            ),
        }
        self.read_window_display(id);
    }

    /// The mode, the video mode and the listed monitor that `fullscreen` on
    /// `window` stands for. A fullscreen window is on the monitor its
    /// fullscreen names; any other is where winit last saw it.
    pub(super) fn display_of(
        &self,
        window: &Window,
        fullscreen: Option<Fullscreen>,
    ) -> (WindowMode, Option<VideoMode>, Option<String>) {
        let (mode, video_mode, monitor) = match fullscreen {
            None => (WindowMode::Windowed, None, None),
            Some(Fullscreen::Borderless(monitor)) => (WindowMode::Borderless, None, monitor),
            Some(Fullscreen::Exclusive(held)) => {
                (WindowMode::Exclusive, Some(video_mode_of(&held)), Some(held.monitor()))
            }
        };
        let monitor = monitor
            .or_else(|| window.current_monitor())
            .and_then(|handle| self.monitors.name(&handle).map(str::to_string));
        (mode, video_mode, monitor)
    }

    /// Write into the state of window `id` the mode, video mode and monitor
    /// winit says it has.
    pub(super) fn read_window_display(&mut self, id: AcaciaWindowId) {
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let (mode, video_mode, monitor) = self.display_of(window, window.fullscreen());
        self.update_window_state(id, |state| {
            state.fullscreen = mode;
            state.video_mode = video_mode;
            state.monitor.clone_from(&monitor);
        });
    }
}
