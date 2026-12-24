use std::collections::BTreeMap;

use acacia_app::WindowMode;
use acacia_core::Resource;
use acacia_ecs::{Phase, World};
use acacia_window::{WindowCommands, WindowId, WindowState, Windows};

/// The sizes the editor gives a window in logical pixels. A window's own
/// sizes are in physical pixels, so [`keep`] works them out at the scale
/// factor the window has.
#[derive(Debug, PartialEq)]
pub(crate) struct LogicalSizes {
    /// The smallest the window can be made.
    pub(crate) min: [u32; 2],
    /// The size a window that opened smaller takes the first time it is
    /// neither maximized, fullscreen nor minimized. The main window opens at
    /// its project's default size in physical pixels, before its scale factor
    /// is known, and maximized. A size that goes past this one on either side
    /// is the platform's choice, such as half the screen, and stays.
    pub(crate) opening: Option<[u32; 2]>,
}

struct Kept {
    sizes: LogicalSizes,
    /// The window's scale factor when its minimum size was last set.
    min_scale: Option<f64>,
}

impl Kept {
    /// The minimum size to set for `window` in physical pixels, when its
    /// scale factor is not the one it was last set at.
    fn take_min(&mut self, window: &WindowState) -> Option<[u32; 2]> {
        let scale = window.scale_factor;
        let last = self.min_scale.replace(scale);
        (last != Some(scale)).then(|| physical(self.sizes.min, scale))
    }

    /// The opening size to ask for in physical pixels, once `window` is
    /// restored and when it is smaller.
    fn take_opening(&mut self, window: &WindowState) -> Option<[u32; 2]> {
        let restored = !window.maximized && !window.minimized && matches!(window.fullscreen, WindowMode::Windowed);
        let size = self.sizes.opening.take_if(|_| restored)?;
        let [width, height] = physical(size, window.scale_factor);
        let smaller =
            window.width <= width && window.height <= height && [window.width, window.height] != [width, height];
        smaller.then_some([width, height])
    }
}

/// The windows [`keep`] holds to their logical sizes.
#[derive(Default)]
struct WindowSizes(BTreeMap<WindowId, Kept>);
impl Resource for WindowSizes {}

pub(crate) fn install(app: &mut acacia_app::App) {
    app.add_exclusive_system(Phase::LateUpdate, keep);
}

/// Hold the window `id` to `sizes` for as long as it exists.
pub(crate) fn track(world: &mut World, id: WindowId, sizes: LogicalSizes) {
    if world.get_resource::<WindowSizes>().is_none() {
        world.insert_resource(WindowSizes::default());
    }
    let kept = Kept { sizes, min_scale: None };
    world.resource_mut::<WindowSizes>().0.insert(id, kept);
}

/// `logical` in physical pixels at `scale_factor`.
pub(crate) fn physical(logical: [u32; 2], scale_factor: f64) -> [u32; 2] {
    logical.map(|side| (f64::from(side) * scale_factor).round() as u32)
}

/// Set each tracked window's minimum size again whenever its scale factor
/// changes, a move to another monitor included, and ask for its opening size
/// once. A window that is gone is forgotten.
pub(crate) fn keep(world: &mut World) {
    world.resource_scope::<WindowSizes, _>(|world, mut tracked| {
        if world.get_resource::<Windows>().is_none() {
            return;
        }
        tracked.0.retain(|&id, kept| {
            let due = world
                .resource::<Windows>()
                .get(id)
                .map(|window| (kept.take_min(window), kept.take_opening(window)));
            let Some((min, opening)) = due else {
                return false;
            };
            if min.is_some() {
                world.resource_mut::<WindowCommands>().set_min_size_for(id, min);
            }
            if let Some([width, height]) = opening {
                world.resource_mut::<WindowCommands>().set_size_for(id, width, height);
            }
            true
        });
    });
}

#[cfg(test)]
#[path = "tests/window_sizes.rs"]
mod tests;
