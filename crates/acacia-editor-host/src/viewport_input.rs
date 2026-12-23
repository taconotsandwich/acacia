use acacia_core::{NodePose3D, Rect};
use acacia_editor::state::BuiltinTool;
use acacia_editor_protocol::viewport::ToolModifiers;
use glam::{Quat, Vec3};
use std::collections::{BTreeMap, HashSet};

use crate::world_view::light_handles::LightEdit;
use crate::world_view::{OrientationHit, ViewAxis};
mod actions;
pub use actions::ViewportViewModeError;
mod interaction;
pub use interaction::{ViewportPointer, frame_selection};
mod play;
pub use play::GameKey;
mod tool;
pub use tool::{WorldPointer, WorldPointerPhase, apply_active_tool};

/// How far, in logical pixels, the pointer may move between press and
/// release for the release to count as a click.
pub const CLICK_SLOP: f32 = 4.0;

/// Drag interaction the viewport mouse is currently driving.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DragMode {
    Orbit,
    Pan,
    Look,
    /// Dragging a transform-gizmo axis handle; viewport-moved drives the
    /// selected node's transform instead of the camera.
    Gizmo,
    /// Dragging a handle of the selected light; viewport-moved drives the
    /// light field the handle edits.
    Light,
    /// Dragging a box selection; viewport-moved grows the marquee.
    Box,
    /// A World View extension holds the pointer, as a package's handle drag.
    Extension,
    /// Dragging the move gizmo a World View extension placed; each move
    /// reaches the extension.
    Anchor,
}

/// How a box selection changes the selection, by the modifiers held when
/// it is let go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BoxSelectMode {
    /// The nodes in the box become the selection.
    #[default]
    Replace,
    /// The nodes in the box join the selection.
    Add,
    /// The nodes in the box leave the selection.
    Remove,
}

impl BoxSelectMode {
    /// The mode `modifiers` choose: Command on macOS, Control elsewhere,
    /// removes, even with Shift; else Shift adds; else the box replaces the
    /// selection.
    pub fn from_modifiers(modifiers: ToolModifiers) -> Self {
        let remove = if cfg!(target_os = "macos") {
            modifiers.meta
        } else {
            modifiers.control
        };
        if remove {
            Self::Remove
        } else if modifiers.shift {
            Self::Add
        } else {
            Self::Replace
        }
    }
}

/// A left press that becomes a box selection once the pointer leaves
/// [`CLICK_SLOP`] of it, and a click on what it landed on otherwise.
struct BoxPress {
    /// Where the press landed, in logical and in buffer pixels.
    point: (f32, f32),
    buffer: [f32; 2],
    /// The node under the press, which a click selects.
    picked: Option<String>,
    /// Whether the pointer has left the click slop.
    dragging: bool,
}

/// How a box press ended.
enum BoxPressEnd {
    /// A click on the node the press landed on, or on empty space.
    Click(Option<String>),
    /// A box selection over this rectangle, in buffer pixels.
    Box(Rect),
}

/// The rectangle, in buffer pixels, with corners `a` and `b`.
fn spanned(a: [f32; 2], b: [f32; 2]) -> Rect {
    let (a, b) = (glam::Vec2::from_array(a), glam::Vec2::from_array(b));
    Rect::from_min_max(a.min(b), a.max(b))
}

/// UI-thread input state for the viewport camera: the active mouse drag, whether
/// the right button is held (which gates WASD/QE freelook, Unity-style), the last
/// cursor position for delta tracking, and the currently held fly keys.
#[derive(Default)]
pub struct ViewportInput {
    active: Option<DragMode>,
    right_down: bool,
    last: Option<(f32, f32)>,
    gizmo_start: Option<(String, NodePose3D)>,
    /// The light field a handle drag edits, at its value when grabbed.
    light_start: Option<LightEdit>,
    /// The orientation widget part a left press landed on, and where.
    orientation_press: Option<(OrientationHit, (f32, f32))>,
    /// The left press a drag turns into a box selection.
    box_press: Option<BoxPress>,
    held_keys: HashSet<String>,
    /// Mouse buttons currently held over the viewport while playing, forwarded to
    /// the running game each pointer event as `Mouse/<name>` control names.
    play_buttons: Vec<String>,
    /// Keyboard controls currently held from Game View focus, forwarded to the
    /// runtime backend without sharing the editor camera's WASD/QE fly state.
    play_keys: Vec<String>,
    /// The game of Play the keys and buttons above are held in, by its place
    /// in Play's list.
    play_game: Option<usize>,
    /// The game each key went down in, until the key is let go. A key no game
    /// got has none.
    play_key_games: BTreeMap<String, Option<usize>>,
    composition: play::GameComposition,
    play_position: [f32; 2],
}

impl ViewportInput {
    /// Camera-space freelook direction from the held keys, or zero when the right
    /// button is not held. x=right, y=up, z=back (so W = forward = -Z).
    pub fn fly_dir(&self) -> Vec3 {
        if !self.right_down {
            return Vec3::ZERO;
        }
        let mut dir = Vec3::ZERO;
        if self.held_keys.contains("KeyW") {
            dir.z -= 1.0;
        }
        if self.held_keys.contains("KeyS") {
            dir.z += 1.0;
        }
        if self.held_keys.contains("KeyA") {
            dir.x -= 1.0;
        }
        if self.held_keys.contains("KeyD") {
            dir.x += 1.0;
        }
        if self.held_keys.contains("KeyE") {
            dir.y += 1.0;
        }
        if self.held_keys.contains("KeyQ") {
            dir.y -= 1.0;
        }
        dir
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ViewportKeyAction {
    Frame,
    Tool(BuiltinTool),
    None,
}

impl ViewportInput {
    pub fn drag_mode(&self) -> Option<DragMode> {
        self.active
    }

    pub fn begin_camera_drag(&mut self, button: &str, alt: bool) {
        self.active = match button {
            "right" => {
                self.right_down = true;
                Some(DragMode::Look)
            }
            "middle" => Some(DragMode::Pan),
            "left" if alt => Some(DragMode::Orbit),
            _ => None,
        };
        self.last = None;
    }

    pub fn begin_gizmo_drag(&mut self, start: Option<(String, NodePose3D)>, point: (f32, f32)) {
        self.active = Some(DragMode::Gizmo);
        self.gizmo_start = start;
        self.last = Some(point);
    }

    /// Start dragging the light handle that grabbed `start`.
    pub fn begin_light_drag(&mut self, start: LightEdit) {
        self.active = Some(DragMode::Light);
        self.light_start = Some(start);
        self.last = None;
    }

    /// Start a drag an extension of the World View holds.
    pub fn begin_extension_drag(&mut self, point: (f32, f32)) {
        self.active = Some(DragMode::Extension);
        self.last = Some(point);
    }

    /// Start dragging the move gizmo an extension placed.
    pub fn begin_anchor_drag(&mut self, point: (f32, f32)) {
        self.active = Some(DragMode::Anchor);
        self.last = Some(point);
    }

    /// Start a press on the orientation widget at `point`: a drag from it
    /// orbits the view, and a release close by clicks `hit`.
    pub fn begin_orientation_press(&mut self, hit: OrientationHit, point: (f32, f32)) {
        self.active = Some(DragMode::Orbit);
        self.last = Some(point);
        self.orientation_press = Some((hit, point));
    }

    /// The axis a release at `point` clicks: the disc the press landed on,
    /// when the pointer stayed within [`CLICK_SLOP`] of the press.
    pub fn orientation_click(&mut self, point: (f32, f32)) -> Option<ViewAxis> {
        let (hit, (x, y)) = self.orientation_press.take()?;
        let OrientationHit::Axis(axis) = hit else {
            return None;
        };
        ((point.0 - x).hypot(point.1 - y) <= CLICK_SLOP).then_some(axis)
    }

    /// Hold a left press at `point`, buffer pixel `buffer`, on `picked`: a
    /// drag turns it into a box selection, a release in place clicks.
    fn begin_box_press(&mut self, picked: Option<String>, point: (f32, f32), buffer: [f32; 2]) {
        self.box_press = Some(BoxPress {
            point,
            buffer,
            picked,
            dragging: false,
        });
    }

    /// Move the held press to `point`, buffer pixel `buffer`: the marquee,
    /// in buffer pixels, once the pointer has left [`CLICK_SLOP`] of the
    /// press.
    fn box_drag_to(&mut self, point: (f32, f32), buffer: [f32; 2]) -> Option<Rect> {
        let press = self.box_press.as_mut()?;
        if !press.dragging && (point.0 - press.point.0).hypot(point.1 - press.point.1) <= CLICK_SLOP {
            return None;
        }
        press.dragging = true;
        self.active = Some(DragMode::Box);
        Some(spanned(press.buffer, buffer))
    }

    /// End the held press at `point`, buffer pixel `buffer`, and every drag
    /// with it: a box selection when the pointer left [`CLICK_SLOP`] of the
    /// press, else a click.
    fn end_box_press(&mut self, point: (f32, f32), buffer: [f32; 2]) -> Option<BoxPressEnd> {
        let press = self.box_press.take()?;
        self.end_drag();
        let moved = (point.0 - press.point.0).hypot(point.1 - press.point.1) > CLICK_SLOP;
        Some(if press.dragging || moved {
            BoxPressEnd::Box(spanned(press.buffer, buffer))
        } else {
            BoxPressEnd::Click(press.picked)
        })
    }

    pub fn end_drag(&mut self) -> Option<(String, NodePose3D)> {
        let transform = if self.active == Some(DragMode::Gizmo) {
            self.gizmo_start.take()
        } else {
            None
        };
        self.active = None;
        self.right_down = false;
        self.last = None;
        self.orientation_press = None;
        self.light_start = None;
        self.box_press = None;
        transform
    }

    pub fn cancel_drag(&mut self) -> Option<(String, NodePose3D)> {
        self.held_keys.clear();
        self.end_drag()
    }

    pub fn camera_motion(&mut self, x: f32, y: f32) -> Option<(DragMode, f32, f32)> {
        let mode = self.active?;
        if matches!(
            mode,
            DragMode::Gizmo | DragMode::Light | DragMode::Box | DragMode::Extension | DragMode::Anchor
        ) {
            return None;
        }
        let delta = self.last.map(|(lx, ly)| (x - lx, y - ly));
        self.last = Some((x, y));
        delta
            .filter(|(dx, dy)| *dx != 0.0 || *dy != 0.0)
            .map(|(dx, dy)| (mode, dx, dy))
    }

    pub fn key(&mut self, key: &str, pressed: bool) -> ViewportKeyAction {
        if key == "KeyF" {
            return if pressed {
                ViewportKeyAction::Frame
            } else {
                ViewportKeyAction::None
            };
        }
        let action = if pressed && !self.right_down {
            match key {
                "KeyQ" => ViewportKeyAction::Tool(BuiltinTool::Select),
                "KeyW" => ViewportKeyAction::Tool(BuiltinTool::Move),
                "KeyE" => ViewportKeyAction::Tool(BuiltinTool::Rotate),
                "KeyR" => ViewportKeyAction::Tool(BuiltinTool::Scale),
                _ => ViewportKeyAction::None,
            }
        } else {
            ViewportKeyAction::None
        };
        if pressed {
            self.held_keys.insert(key.to_owned());
        } else {
            self.held_keys.remove(key);
        }
        action
    }

    fn set_game_position(&mut self, x: f32, y: f32) {
        self.play_position = [x, y];
    }

    fn release_game_input(&mut self) -> Option<[f32; 2]> {
        let held = !self.play_keys.is_empty() || !self.play_buttons.is_empty();
        self.play_keys.clear();
        self.play_buttons.clear();
        held.then_some(self.play_position)
    }

    fn game_pointer(&mut self, button: &str, kind: &str) -> Vec<String> {
        play::update_play_buttons(&mut self.play_buttons, button, kind)
    }

    /// Physical control transitions and committed text arrive separately from
    /// native windows. Updating a held key must never synthesize text input.
    fn game_control(&mut self, control: &str, pressed: bool) -> Vec<String> {
        if pressed {
            if !self.play_keys.iter().any(|held| held == control) {
                self.play_keys.push(control.to_owned());
            }
        } else {
            self.play_keys.retain(|held| held != control);
        }
        self.play_keys.clone()
    }
}

/// The selected node's local transform (for seeding a gizmo drag), read from the
/// session snapshot. `None` when nothing is selected.
pub fn selected_transform(snapshot: &acacia_editor::state::EditorPanelSnapshot) -> Option<(String, NodePose3D)> {
    let id = snapshot.selected_node_id.clone();
    if id.is_empty() {
        return None;
    }
    snapshot.nodes.iter().find(|node| node.id == id).and_then(|node| {
        node.transform_3d_shape().map(|(position, rotation, scale)| {
            (
                id,
                NodePose3D::new(
                    Vec3::from_array(position),
                    Quat::from_array(rotation),
                    Vec3::from_array(scale),
                ),
            )
        })
    })
}

#[cfg(test)]
#[path = "tests/viewport_input/mod.rs"]
mod tests;
