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
    /// The size a window that opened at another one takes the first time it
    /// is neither maximized, fullscreen nor minimized. The main window opens
    /// at its project's default size in physical pixels, before its scale
    /// factor is known, and maximized.
    pub(crate) opening: Option<[u32; 2]>,
}

struct Kept {
    sizes: LogicalSizes,
    /// The window's scale factor when its minimum size was last set.
    min_scale: Option<f64>,
}

impl Kept {
    /// What `window` has still to be told, in physical pixels at its scale
    /// factor: its minimum size, when its scale factor is not the one it was
    /// last set at, and its opening size, once it is restored.
    fn due(&self, window: &WindowState) -> (Option<[u32; 2]>, Option<[u32; 2]>) {
        let scale = window.scale_factor;
        let restored = !window.maximized && !window.minimized && matches!(window.fullscreen, WindowMode::Windowed);
        let min = (self.min_scale != Some(scale)).then(|| physical(self.sizes.min, scale));
        let opening = self.sizes.opening.filter(|_| restored);
        (min, opening.map(|size| physical(size, scale)))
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
/// once. A window that is gone is forgotten. A frame that finds nothing due
/// writes nothing.
pub(crate) fn keep(world: &mut World) {
    let settled = {
        let (Some(tracked), Some(windows)) = (world.get_resource::<WindowSizes>(), world.get_resource::<Windows>())
        else {
            return;
        };
        let settled =
            |(id, kept): (&WindowId, &Kept)| windows.get(*id).is_some_and(|window| kept.due(window) == (None, None));
        tracked.0.iter().all(settled)
    };
    if settled {
        return;
    }
    let mut tracked = std::mem::take(world.resource_mut::<WindowSizes>());
    tracked.0.retain(|&id, kept| {
        let window = world
            .resource::<Windows>()
            .get(id)
            .map(|window| (window.scale_factor, kept.due(window)));
        let Some((scale, (min, opening))) = window else {
            return false;
        };
        let commands = world.resource_mut::<WindowCommands>();
        if min.is_some() {
            kept.min_scale = Some(scale);
            commands.set_min_size_for(id, min);
        }
        if let Some([width, height]) = opening {
            kept.sizes.opening = None;
            commands.set_size_for(id, width, height);
        }
        true
    });
    *world.resource_mut::<WindowSizes>() = tracked;
}

#[cfg(test)]
#[path = "tests/window_sizes.rs"]
mod tests;
