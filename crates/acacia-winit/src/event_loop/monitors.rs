//! The monitors winit lists, as the window model reports them.
//!
//! winit sends no event when a monitor is plugged in, pulled or changes its
//! mode, so the list is read again about once a second and reported when what
//! it says of a monitor differs. Reading a monitor's name, place and size is
//! cheap everywhere; its refresh rate and video modes are not, so those are
//! read only when the cheap facts changed.

use acacia_core::Vector2Int;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

use acacia_window::{MonitorInfo, VideoMode};
use winit::event_loop::ActiveEventLoop;
use winit::monitor::{MonitorHandle, VideoModeHandle};
use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

use super::AcaciaApp;

/// How long the list goes unread between two looks at it.
#[cfg(not(target_arch = "wasm32"))]
const POLL_INTERVAL: Duration = Duration::from_secs(1);

/// What a platform lets a window ask of its monitors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct MonitorPlatform {
    /// Whether the platform says where a monitor is on the desktop, and so
    /// lets a window that is not fullscreen be moved to one.
    pub(super) positions: bool,
    /// Whether a window can switch a monitor to another video mode.
    pub(super) exclusive_fullscreen: bool,
}

impl MonitorPlatform {
    /// Wayland keeps the desktop's layout and its video modes to the
    /// compositor. The web and the mobile platforms show one display in the
    /// mode it is in.
    pub(super) const fn new(wayland: bool) -> Self {
        let one_display = cfg!(any(target_os = "ios", target_os = "android", target_arch = "wasm32"));
        Self {
            positions: !wayland,
            exclusive_fullscreen: !wayland && !one_display,
        }
    }

    fn of(event_loop: &ActiveEventLoop) -> Self {
        let wayland = event_loop
            .display_handle()
            .is_ok_and(|display| matches!(display.as_raw(), RawDisplayHandle::Wayland(_)));
        Self::new(wayland)
    }
}

/// What winit says of one monitor.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ReportedMonitor {
    pub(super) name: Option<String>,
    pub(super) position: [i32; 2],
    pub(super) size: [u32; 2],
    pub(super) scale_factor: f64,
    pub(super) refresh_rate_millihertz: Option<u32>,
    pub(super) is_primary: bool,
    pub(super) video_modes: Vec<VideoMode>,
}

/// The list the window model takes for the monitors `reported`, in their
/// order: each under a name no other has, without a position or video modes
/// where `platform` has none, and with its modes smallest first, one for
/// every bit depth winit lists a mode at.
pub(super) fn list_monitors(reported: Vec<ReportedMonitor>, platform: MonitorPlatform) -> Vec<MonitorInfo> {
    let names = unique_names(reported.iter().map(|monitor| monitor.name.as_deref()));
    reported
        .into_iter()
        .zip(names)
        .map(|(monitor, name)| {
            let mut video_modes = if platform.exclusive_fullscreen {
                monitor.video_modes
            } else {
                Vec::new()
            };
            video_modes.sort_unstable();
            video_modes.dedup();
            let mut info = MonitorInfo::default();
            info.name = name;
            info.position = platform.positions.then_some(Vector2Int::from_array(monitor.position));
            [info.width, info.height] = monitor.size;
            info.scale_factor = monitor.scale_factor;
            info.refresh_rate_millihertz = monitor.refresh_rate_millihertz;
            info.is_primary = monitor.is_primary;
            info.video_modes = video_modes;
            info
        })
        .collect()
}

/// A name for each monitor that no other in the list has. A monitor the
/// platform leaves unnamed is `Monitor`, and one whose name is already taken
/// gets its place among those sharing it: `DP-1`, `DP-1 (2)`.
pub(super) fn unique_names<'a>(names: impl Iterator<Item = Option<&'a str>>) -> Vec<String> {
    let mut unique: Vec<String> = Vec::new();
    for name in names {
        let base = name.map(str::trim).filter(|name| !name.is_empty()).unwrap_or("Monitor");
        let mut candidate = base.to_string();
        let mut copy = 1;
        while unique.contains(&candidate) {
            copy += 1;
            candidate = format!("{base} ({copy})");
        }
        unique.push(candidate);
    }
    unique
}

/// The resolution and refresh rate of a mode winit lists.
pub(super) fn video_mode_of(mode: &VideoModeHandle) -> VideoMode {
    let size = mode.size();
    VideoMode {
        width: size.width,
        height: size.height,
        refresh_rate_millihertz: mode.refresh_rate_millihertz(),
    }
}

/// What is read of a monitor on every look at the list.
#[derive(Clone, Debug, PartialEq)]
struct SeenMonitor {
    handle: MonitorHandle,
    name: Option<String>,
    position: [i32; 2],
    size: [u32; 2],
    scale_factor: f64,
}

impl SeenMonitor {
    fn of(handle: MonitorHandle) -> Self {
        let position = handle.position();
        let size = handle.size();
        Self {
            name: handle.name(),
            position: [position.x, position.y],
            size: [size.width, size.height],
            scale_factor: handle.scale_factor(),
            handle,
        }
    }
}

/// The monitors last reported to the window model, each with the handle
/// winit knows it by.
#[derive(Default)]
pub(super) struct ListedMonitors {
    seen: Vec<SeenMonitor>,
    /// The name each of `seen` is listed under, in the same order.
    names: Vec<String>,
    reported: bool,
    platform: MonitorPlatform,
    #[cfg(not(target_arch = "wasm32"))]
    looked: Option<Instant>,
}

impl ListedMonitors {
    /// What the platform lets a window ask of the monitors.
    pub(super) fn platform(&self) -> MonitorPlatform {
        self.platform
    }

    /// The handle of the monitor listed as `name`.
    pub(super) fn handle(&self, name: &str) -> Option<&MonitorHandle> {
        let index = self.names.iter().position(|listed| listed == name)?;
        Some(&self.seen[index].handle)
    }

    /// The name `handle` is listed under.
    pub(super) fn name(&self, handle: &MonitorHandle) -> Option<&str> {
        let index = self.seen.iter().position(|seen| seen.handle == *handle)?;
        Some(&self.names[index])
    }
}

impl AcaciaApp {
    /// Read the monitors winit lists and report them when they are the first
    /// read or differ from the last.
    pub(super) fn refresh_monitors(&mut self, event_loop: &ActiveEventLoop) {
        let seen: Vec<SeenMonitor> = event_loop.available_monitors().map(SeenMonitor::of).collect();
        if self.monitors.reported && self.monitors.seen == seen {
            return;
        }
        let platform = MonitorPlatform::of(event_loop);
        let primary = event_loop.primary_monitor();
        let reported = seen
            .iter()
            .map(|monitor| ReportedMonitor {
                name: monitor.name.clone(),
                position: monitor.position,
                size: monitor.size,
                scale_factor: monitor.scale_factor,
                refresh_rate_millihertz: monitor.handle.refresh_rate_millihertz(),
                is_primary: primary.as_ref() == Some(&monitor.handle),
                video_modes: if platform.exclusive_fullscreen {
                    monitor.handle.video_modes().map(|mode| video_mode_of(&mode)).collect()
                } else {
                    Vec::new()
                },
            })
            .collect();
        let list = list_monitors(reported, platform);
        self.monitors.names = list.iter().map(|monitor| monitor.name.clone()).collect();
        self.monitors.seen = seen;
        self.monitors.reported = true;
        self.monitors.platform = platform;
        acacia_window::engine::report_monitors(&mut self.app.world, list);
    }

    /// Look at the monitors again when the last look is old enough, and read
    /// what every window's mode and monitor now are: a platform that moves a
    /// window or changes its mode later than it was asked says so by no
    /// event of its own.
    pub(super) fn poll_monitors(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.windows.is_empty() {
                return;
            }
            // The list was read when the first window opened, so the first
            // look after that is a whole interval later.
            let now = Instant::now();
            let looked = *self.monitors.looked.get_or_insert(now);
            if now.duration_since(looked) < POLL_INTERVAL {
                return;
            }
            self.monitors.looked = Some(now);
            self.refresh_monitors(event_loop);
            let ids: Vec<_> = self.windows.keys().copied().collect();
            for id in ids {
                self.read_window_display(id);
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = event_loop;
    }
}
