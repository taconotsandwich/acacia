//! The sizes a tool names in logical pixels for its windows, whose own sizes
//! are in physical pixels.

use std::collections::BTreeMap;

use acacia_app::{PlayerSettings, WindowMode};
use acacia_ecs::{Resource, World};

use crate::{WindowCommands, WindowState, Windows};
use acacia_core::WindowId;

/// The sizes a tool gives a window in logical pixels. A window's own sizes
/// are in physical pixels, so [`keep_logical_sizes`] works them out at the
/// scale factor the window has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogicalSizes {
    /// The smallest the window can be made.
    pub min: [u32; 2],
    /// The largest the window can be made, or `None` when unbounded.
    pub max: Option<[u32; 2]>,
    /// The size a window that opened smaller takes the first time it is
    /// neither maximized, fullscreen nor minimized. The primary window opens
    /// at its project's default size in physical pixels, before its scale
    /// factor is known, and maximized. A size that goes past this one on
    /// either side is the platform's choice, such as half the screen, and
    /// stays.
    ///
    /// The window is owed this size until it has it, or until anyone resizes
    /// it, because a request can be lost: a platform may report a window
    /// maximized only some frames after it was asked to maximize it, and
    /// ignore a size asked for in between. So the window is asked at once,
    /// and again each time it is restored. One the platform never maximizes
    /// takes the size right away.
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
        Self {
            min,
            max: None,
            opening,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Kept {
    sizes: LogicalSizes,
    /// The window's scale factor when its minimum size was last set.
    min_scale: Option<f64>,
    /// The logical maximum size and scale factor last sent as `SetMaxSize`,
    /// or `None` when no maximum is applied.
    max_sent: Option<([u32; 2], f64)>,
    /// The size and scale factor the window had when its opening size was
    /// last asked for, if it has stayed restored since.
    asked_at: Option<([u32; 2], f64)>,
}

impl Kept {
    /// Whether `window` as it stands leaves nothing to ask of it and nothing
    /// to remember.
    fn is_settled(&self, window: &WindowState) -> bool {
        let mut seen = *self;
        seen.take_min(window);
        seen.take_max(window);
        seen.due_opening(window);
        seen == *self
    }

    /// The minimum size to set for `window` in physical pixels, when its
    /// scale factor is not the one it was last set at.
    fn take_min(&mut self, window: &WindowState) -> Option<[u32; 2]> {
        let scale = window.scale_factor;
        let last = self.min_scale.replace(scale);
        (last != Some(scale)).then(|| physical_size(self.sizes.min, scale))
    }

    /// The maximum size command to issue for `window` in physical pixels:
    /// `Some(Some(size))` when bounded and unset or its scale changed,
    /// `Some(None)` when a previously set bound was cleared, and `None` when
    /// already applied or never bounded.
    fn take_max(&mut self, window: &WindowState) -> Option<Option<[u32; 2]>> {
        let scale = window.scale_factor;
        match self.sizes.max {
            Some(max) if self.max_sent != Some((max, scale)) => {
                self.max_sent = Some((max, scale));
                Some(Some(physical_size(max, scale)))
            }
            None if self.max_sent.take().is_some() => Some(None),
            _ => None,
        }
    }

    /// The opening size to ask for in physical pixels, when `window` is
    /// restored, smaller, and was not asked as it stands. The size is owed no
    /// more once the window is not smaller, or changed its size at the same
    /// scale after it was asked: that is the platform's answer or the user's
    /// own choice.
    fn due_opening(&mut self, window: &WindowState) -> Option<[u32; 2]> {
        let opening = self.sizes.opening?;
        let restored = !window.maximized && !window.minimized && matches!(window.fullscreen, WindowMode::Windowed);
        if !restored {
            self.asked_at = None;
            return None;
        }
        let size = [window.width, window.height];
        let scale = window.scale_factor;
        let [width, height] = physical_size(opening, scale);
        let smaller = size[0] <= width && size[1] <= height && size != [width, height];
        let resized = self.asked_at.is_some_and(|(asked, at)| at == scale && asked != size);
        if !smaller || resized {
            self.sizes.opening = None;
            return None;
        }
        let asked = self.asked_at.replace((size, scale));
        (asked != Some((size, scale))).then_some([width, height])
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
    let mut tracked = world.resource_mut::<WindowSizes>();
    let kept = match tracked.0.get(&id).copied() {
        Some(previous) => Kept {
            sizes,
            min_scale: (previous.sizes.min == sizes.min)
                .then_some(previous.min_scale)
                .flatten(),
            max_sent: previous.max_sent,
            asked_at: (previous.sizes.opening == sizes.opening)
                .then_some(previous.asked_at)
                .flatten(),
        },
        None => Kept {
            sizes,
            min_scale: None,
            max_sent: None,
            asked_at: None,
        },
    };
    tracked.0.insert(id, kept);
}

/// `logical` in physical pixels at `scale_factor`.
pub fn physical_size(logical: [u32; 2], scale_factor: f64) -> [u32; 2] {
    logical.map(|side| (f64::from(side) * scale_factor).round() as u32)
}

/// Set each tracked window's minimum and maximum size again whenever its scale
/// factor or bounds change, a move to another monitor included, and ask for
/// its opening size while it is owed. A window that is gone is forgotten. A
/// tool that names logical sizes runs it in `LateUpdate`, after the systems
/// that open its windows. A frame in which nothing is due writes no resource.
pub fn keep_logical_sizes(world: &mut World) {
    world.resource_scope::<WindowSizes, _>(|world, mut tracked| {
        let settled = world.get_resource::<Windows>().is_none_or(|windows| {
            tracked
                .0
                .iter()
                .all(|(&id, kept)| windows.get(id).is_some_and(|window| kept.is_settled(window)))
        });
        if settled {
            return;
        }
        tracked.0.retain(|&id, kept| {
            let due = world
                .resource::<Windows>()
                .get(id)
                .map(|window| (kept.take_min(window), kept.take_max(window), kept.due_opening(window)));
            let Some((min, max, opening)) = due else {
                return false;
            };
            if min.is_some() {
                world.resource_mut::<WindowCommands>().set_min_size_for(id, min);
            }
            if let Some(max) = max {
                world.resource_mut::<WindowCommands>().set_max_size_for(id, max);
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
