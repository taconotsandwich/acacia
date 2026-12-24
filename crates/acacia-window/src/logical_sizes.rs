//! The sizes a tool names in logical pixels for its windows, whose own sizes
//! are in physical pixels.

use std::collections::BTreeMap;

use acacia_app::{PlayerSettings, WindowMode};
use acacia_ecs::{Resource, World};

use crate::{WindowCommands, WindowId, WindowState, Windows};

/// The sizes a tool gives a window in logical pixels. A window's own sizes
/// are in physical pixels, so [`keep_logical_sizes`] works them out at the
/// scale factor the window has.
#[derive(Debug, PartialEq)]
pub struct LogicalSizes {
    /// The smallest the window can be made.
    pub min: [u32; 2],
    /// The size a window that opened smaller takes the first time it is
    /// neither maximized, fullscreen nor minimized. The primary window opens
    /// at its project's default size in physical pixels, before its scale
    /// factor is known, and maximized. A size that goes past this one on
    /// either side is the platform's choice, such as half the screen, and
    /// stays.
    pub opening: Option<[u32; 2]>,
}

impl LogicalSizes {
    /// The sizes of a tool's primary window: no smaller than `min`, and for
    /// its opening size the default size of the tool's own project, once the
    /// project's settings are loaded.
    pub fn of_primary(world: &World, min: [u32; 2]) -> Self {
        let opening = world
            .get_resource::<PlayerSettings>()
            .map(|player| [player.default_width, player.default_height]);
        Self { min, opening }
    }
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
        (last != Some(scale)).then(|| physical_size(self.sizes.min, scale))
    }

    /// The opening size to ask for in physical pixels, once `window` is
    /// restored and when it is smaller.
    fn take_opening(&mut self, window: &WindowState) -> Option<[u32; 2]> {
        let restored = !window.maximized && !window.minimized && matches!(window.fullscreen, WindowMode::Windowed);
        let size = self.sizes.opening.take_if(|_| restored)?;
        let [width, height] = physical_size(size, window.scale_factor);
        let smaller =
            window.width <= width && window.height <= height && [window.width, window.height] != [width, height];
        smaller.then_some([width, height])
    }
}

/// The windows [`keep_logical_sizes`] holds to their logical sizes.
#[derive(Default)]
struct WindowSizes(BTreeMap<WindowId, Kept>);
impl Resource for WindowSizes {}

/// Hold the window `id` to `sizes` for as long as it exists, in an app that
/// runs [`keep_logical_sizes`].
pub fn track_logical_sizes(world: &mut World, id: WindowId, sizes: LogicalSizes) {
    if world.get_resource::<WindowSizes>().is_none() {
        world.insert_resource(WindowSizes::default());
    }
    let kept = Kept { sizes, min_scale: None };
    world.resource_mut::<WindowSizes>().0.insert(id, kept);
}

/// `logical` in physical pixels at `scale_factor`.
pub fn physical_size(logical: [u32; 2], scale_factor: f64) -> [u32; 2] {
    logical.map(|side| (f64::from(side) * scale_factor).round() as u32)
}

/// Set each tracked window's minimum size again whenever its scale factor
/// changes, a move to another monitor included, and ask for its opening size
/// once. A window that is gone is forgotten. A tool that names logical sizes
/// runs it in `LateUpdate`, after the systems that open its windows.
pub fn keep_logical_sizes(world: &mut World) {
    world.resource_scope::<WindowSizes, _>(|world, tracked| {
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
#[path = "tests/logical_sizes.rs"]
mod tests;
