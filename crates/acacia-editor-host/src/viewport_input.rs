use crate::viewport_contract::TransformValues;
use acacia_editor::state::BuiltinTool;
use glam::Vec3;
use std::collections::HashSet;
mod actions;
mod interaction;
pub use interaction::{frame_selection, ViewportPointer};
mod play;
mod tool;
pub use tool::{apply_active_tool, WorldPointer, WorldPointerPhase};

/// Drag interaction the viewport mouse is currently driving.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DragMode {
    Orbit,
    Pan,
    Look,
    /// Dragging a transform-gizmo axis handle; viewport-moved drives the
    /// selected node's transform instead of the camera.
    Gizmo,
}

/// UI-thread input state for the viewport camera: the active mouse drag, whether
/// the right button is held (which gates WASD/QE freelook, Unity-style), the last
/// cursor position for delta tracking, and the currently held fly keys.
#[derive(Default)]
pub struct ViewportInput {
    active: Option<DragMode>,
    right_down: bool,
    last: Option<(f32, f32)>,
    gizmo_start: Option<(String, TransformValues)>,
    held_keys: HashSet<String>,
    /// Mouse buttons currently held over the viewport while playing, forwarded to
    /// the running game each pointer event as `Mouse/<name>` control names.
    play_buttons: Vec<String>,
    /// Keyboard controls currently held from Game View focus, forwarded to the
    /// runtime backend without sharing the editor camera's WASD/QE fly state.
    play_keys: Vec<String>,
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
        if self.held_keys.contains("w") {
            dir.z -= 1.0;
        }
        if self.held_keys.contains("s") {
            dir.z += 1.0;
        }
        if self.held_keys.contains("a") {
            dir.x -= 1.0;
        }
        if self.held_keys.contains("d") {
            dir.x += 1.0;
        }
        if self.held_keys.contains("e") {
            dir.y += 1.0;
        }
        if self.held_keys.contains("q") {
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

pub struct GameKeyUpdate {
    pub text: Option<String>,
    pub keys: Option<Vec<String>>,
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

    pub fn begin_gizmo_drag(
        &mut self,
        start: Option<(String, TransformValues)>,
        point: (f32, f32),
    ) {
        self.active = Some(DragMode::Gizmo);
        self.gizmo_start = start;
        self.last = Some(point);
    }

    pub fn end_drag(&mut self) -> Option<(String, TransformValues)> {
        let transform = if self.active == Some(DragMode::Gizmo) {
            self.gizmo_start.take()
        } else {
            None
        };
        self.active = None;
        self.right_down = false;
        self.last = None;
        transform
    }

    pub fn cancel_drag(&mut self) -> Option<(String, TransformValues)> {
        self.held_keys.clear();
        self.end_drag()
    }

    pub fn camera_motion(&mut self, x: f32, y: f32) -> Option<(DragMode, f32, f32)> {
        let mode = self.active?;
        if mode == DragMode::Gizmo {
            return None;
        }
        let delta = self.last.map(|(lx, ly)| (x - lx, y - ly));
        self.last = Some((x, y));
        delta
            .filter(|(dx, dy)| *dx != 0.0 || *dy != 0.0)
            .map(|(dx, dy)| (mode, dx, dy))
    }

    pub fn key(&mut self, text: &str, pressed: bool) -> ViewportKeyAction {
        let key = text.to_lowercase();
        if key == "f" {
            return if pressed {
                ViewportKeyAction::Frame
            } else {
                ViewportKeyAction::None
            };
        }
        let action = if pressed && !self.right_down {
            match key.as_str() {
                "q" => ViewportKeyAction::Tool(BuiltinTool::Select),
                "w" => ViewportKeyAction::Tool(BuiltinTool::Move),
                "e" => ViewportKeyAction::Tool(BuiltinTool::Rotate),
                "r" => ViewportKeyAction::Tool(BuiltinTool::Scale),
                _ => ViewportKeyAction::None,
            }
        } else {
            ViewportKeyAction::None
        };
        if pressed {
            self.held_keys.insert(key);
        } else {
            self.held_keys.remove(&key);
        }
        action
    }

    pub fn play_buttons(&self) -> &[String] {
        &self.play_buttons
    }

    pub fn set_game_position(&mut self, x: f32, y: f32) {
        self.play_position = [x, y];
    }

    pub fn release_game_input(&mut self) -> Option<[f32; 2]> {
        let held = !self.play_keys.is_empty() || !self.play_buttons.is_empty();
        self.play_keys.clear();
        self.play_buttons.clear();
        held.then_some(self.play_position)
    }

    pub fn game_pointer(&mut self, button: &str, kind: &str) -> Vec<String> {
        play::update_play_buttons(&mut self.play_buttons, button, kind)
    }

    pub fn game_key(&mut self, text: &str, pressed: bool) -> GameKeyUpdate {
        let text_input = pressed.then(|| play::play_text_input(text)).flatten();
        let keys = play::play_key_name(text).map(|key| self.game_control(&key, pressed));
        GameKeyUpdate {
            text: text_input,
            keys,
        }
    }

    /// Physical control transitions and committed text arrive separately from
    /// native windows. Updating a held key must never synthesize text input.
    pub fn game_control(&mut self, control: &str, pressed: bool) -> Vec<String> {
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
pub fn selected_transform(
    snapshot: &acacia_editor::state::EditorPanelSnapshot,
) -> Option<(String, TransformValues)> {
    let id = snapshot.selected_node_id.clone();
    if id.is_empty() {
        return None;
    }
    snapshot
        .nodes
        .iter()
        .find(|node| node.id == id)
        .and_then(|node| {
            node.transform_3d_shape()
                .map(|(position, rotation, scale)| {
                    (
                        id,
                        TransformValues {
                            position,
                            rotation,
                            scale,
                        },
                    )
                })
        })
}

#[cfg(test)]
#[path = "tests/viewport_input/mod.rs"]
mod tests;
