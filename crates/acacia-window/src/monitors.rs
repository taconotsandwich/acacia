//! The monitors the platform reports and the video modes each can switch to.
//!
//! A monitor is a value, not a handle: the list is what the window backend
//! last reported, and a script keeps a monitor's `name` to find it again. The
//! name is the platform's own, so it survives a restart, and a monitor that is
//! gone is simply not found. No backend has reported while the list's
//! generation is zero: a player reports before its window opens, which is
//! after the startup world's scripts attach, and a player that draws into a
//! host's surface never does.

use acacia_core::Vector2Int;
use acacia_ecs::{Event, Resource, World};
use acacia_events::{EngineEventQueue, EventDraft, EventId, EventPhase};

/// One resolution and refresh rate a monitor can switch to, which exclusive
/// fullscreen takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub struct VideoMode {
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
    /// Refreshes per thousand seconds: 59 940 for 59.94 Hz.
    pub refresh_rate_millihertz: u32,
}

impl VideoMode {
    pub const fn new(width: u32, height: u32, refresh_rate_millihertz: u32) -> Self {
        Self {
            width,
            height,
            refresh_rate_millihertz,
        }
    }
}

/// One monitor as the platform reports it.
///
/// `#[non_exhaustive]`, because a platform says more of a monitor than is read
/// here, such as its high dynamic range and its work area. A window backend
/// starts from [`MonitorInfo::default`] and fills in what its platform says.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct MonitorInfo {
    /// The platform's name for the monitor, made unique in the list. It is
    /// what a game saves to find the monitor again.
    pub name: String,
    /// The top-left corner in desktop physical pixels, or `None` where the
    /// platform does not say, as on Wayland.
    pub position: Option<Vector2Int>,
    /// Width of the current mode in physical pixels.
    pub width: u32,
    /// Height of the current mode in physical pixels.
    pub height: u32,
    /// The platform's convention for how many pixels make a layout pixel.
    pub scale_factor: f64,
    /// Refreshes per thousand seconds of the current mode, or `None` where
    /// the platform does not say.
    pub refresh_rate_millihertz: Option<u32>,
    /// Whether the platform names this its primary monitor. A platform that
    /// names none, as Wayland does, marks none.
    pub is_primary: bool,
    /// The modes exclusive fullscreen can switch the monitor to, smallest
    /// first. Empty where the platform has no exclusive fullscreen: Wayland,
    /// the web and the mobile platforms.
    pub video_modes: Vec<VideoMode>,
}

impl Default for MonitorInfo {
    /// A monitor the platform says nothing of: unnamed, empty and unscaled.
    fn default() -> Self {
        Self {
            name: String::new(),
            position: None,
            width: 0,
            height: 0,
            scale_factor: 1.0,
            refresh_rate_millihertz: None,
            is_primary: false,
            video_modes: Vec::new(),
        }
    }
}

/// The monitors the platform reports, in its order.
#[derive(Debug, Default)]
pub struct Monitors {
    list: Vec<MonitorInfo>,
    generation: u64,
}

impl Resource for Monitors {}

impl Monitors {
    /// Every monitor, in the platform's order. Empty until the window
    /// backend reports, and on a platform that reports none, as the web does.
    pub fn list(&self) -> &[MonitorInfo] {
        &self.list
    }

    /// The monitor named `name`, if the list has it.
    pub fn find(&self, name: &str) -> Option<&MonitorInfo> {
        self.list.iter().find(|monitor| monitor.name == name)
    }

    /// The monitor the platform names its primary, if it names one.
    pub fn primary(&self) -> Option<&MonitorInfo> {
        self.list.iter().find(|monitor| monitor.is_primary)
    }

    /// Moves every time the list changes. Zero until the window backend
    /// first reports.
    pub fn generation(&self) -> u64 {
        self.generation
    }
}

/// The list of monitors changed: one was added, removed or reconfigured, or
/// the window backend reported for the first time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct MonitorsChangedEvent {
    /// The generation of the new list.
    pub generation: u64,
}

impl Event for MonitorsChangedEvent {}

/// Record `list` as the monitors the platform now reports. The first report
/// and every one that differs from the last moves the generation and tells
/// scripts, in Rust through [`MonitorsChangedEvent`] and in C# through the
/// engine event queue. Returns whether the list changed.
pub fn report_monitors(world: &mut World, list: Vec<MonitorInfo>) -> bool {
    if world
        .get_resource::<Monitors>()
        .is_some_and(|monitors| monitors.generation > 0 && monitors.list == list)
    {
        return false;
    }
    if world.get_resource::<Monitors>().is_none() {
        world.insert_resource(Monitors::default());
    }
    let generation = {
        let mut monitors = world.resource_mut::<Monitors>();
        monitors.list = list;
        monitors.generation += 1;
        monitors.generation
    };
    world.register_event::<MonitorsChangedEvent>();
    world.send_event(MonitorsChangedEvent { generation });
    if let Some(mut queue) = world.get_resource_mut::<EngineEventQueue>() {
        let mut draft = EventDraft::new(EventId::MONITORS_CHANGED, EventPhase::Update);
        draft.u64_aux = generation;
        queue.push(draft);
    }
    true
}

#[cfg(test)]
#[path = "tests/monitors.rs"]
mod tests;
