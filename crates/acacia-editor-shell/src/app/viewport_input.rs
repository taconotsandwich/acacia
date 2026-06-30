use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use glam::Vec3;

#[cfg(feature = "editor-package-acacia-render")]
use crate::viewport::{TransformValues, ViewportRenderer};
#[cfg(not(feature = "editor-package-acacia-render"))]
use crate::viewport_base::{GizmoTool, TransformValues, ViewportRenderer};
#[cfg(feature = "editor-package-acacia-render")]
use acacia_gizmos::GizmoTool;

/// Drag interaction the viewport mouse is currently driving.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum DragMode {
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
pub(super) struct ViewportInput {
    pub(super) active: Option<DragMode>,
    pub(super) right_down: bool,
    pub(super) last: Option<(f32, f32)>,
    pub(super) gizmo_start: Option<(String, TransformValues)>,
    pub(super) held_keys: HashSet<String>,
    /// Mouse buttons currently held over the viewport while playing, forwarded to
    /// the running game each pointer event as `Mouse/<name>` control names.
    pub(super) play_buttons: Vec<String>,
    /// Keyboard controls currently held from Game View focus, forwarded to the
    /// runtime backend without sharing the editor camera's WASD/QE fly state.
    pub(super) play_keys: Vec<String>,
}

impl ViewportInput {
    /// Camera-space freelook direction from the held keys, or zero when the right
    /// button is not held. x=right, y=up, z=back (so W = forward = -Z).
    pub(super) fn fly_dir(&self) -> Vec3 {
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

/// Apply a toolbar transform-tool index to the renderer and return the
/// normalized index actually applied (the toolbar highlight binds to it):
/// 0 = Select (gizmo hidden, click picks only), 1 = Move, 2 = Rotate, 3 = Scale.
/// Unknown values clamp to Move so the toolbar and renderer never disagree.
pub(super) fn apply_transform_tool(renderer: &Rc<RefCell<ViewportRenderer>>, tool: i32) -> i32 {
    let mut renderer = renderer.borrow_mut();
    match tool {
        0 => {
            renderer.set_gizmo_visible(false);
            0
        }
        2 => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Rotate);
            2
        }
        3 => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Scale);
            3
        }
        _ => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Move);
            1
        }
    }
}

fn play_button_name(button: &str) -> Option<&'static str> {
    match button {
        "left" => Some("LeftButton"),
        "right" => Some("RightButton"),
        "middle" => Some("MiddleButton"),
        _ => None,
    }
}

pub(super) fn update_play_buttons(
    input: &mut ViewportInput,
    button: &str,
    kind: &str,
) -> Vec<String> {
    if let Some(name) = play_button_name(button) {
        if kind == "down" {
            if !input.play_buttons.iter().any(|held| held == name) {
                input.play_buttons.push(name.to_string());
            }
        } else {
            input.play_buttons.retain(|held| held != name);
        }
    }
    input.play_buttons.clone()
}

pub(super) fn play_key_name(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        if text == " " {
            return Some("Space".to_string());
        }
        return None;
    }
    if trimmed.len() == 1 {
        let ch = trimmed.chars().next()?;
        if ch.is_ascii_alphabetic() {
            return Some(ch.to_ascii_uppercase().to_string());
        }
        if ch.is_ascii_digit() {
            return Some(format!("Alpha{ch}"));
        }
    }
    play_named_key(trimmed)
        .map(str::to_string)
        .or_else(|| (!play_text_input(text).is_some()).then(|| trimmed.to_string()))
}

fn play_named_key(trimmed: &str) -> Option<&'static str> {
    match trimmed {
        "Return" | "Enter" => Some("Enter"),
        "Escape" | "Esc" => Some("Escape"),
        "Tab" => Some("Tab"),
        "Backspace" => Some("Backspace"),
        "Left" | "ArrowLeft" => Some("ArrowLeft"),
        "Right" | "ArrowRight" => Some("ArrowRight"),
        "Up" | "ArrowUp" => Some("ArrowUp"),
        "Down" | "ArrowDown" => Some("ArrowDown"),
        "Shift" | "LeftShift" => Some("LeftShift"),
        "RightShift" => Some("RightShift"),
        "Control" | "Ctrl" | "LeftControl" => Some("LeftControl"),
        "RightControl" => Some("RightControl"),
        "Alt" | "Option" | "LeftAlt" => Some("LeftAlt"),
        "RightAlt" => Some("RightAlt"),
        "Meta" | "Command" | "Super" => Some("Command"),
        _ => None,
    }
}

pub(super) fn play_text_input(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let trimmed = text.trim();
    if !trimmed.is_empty() && play_named_key(trimmed).is_some() {
        return None;
    }
    if text.chars().any(char::is_control) {
        return None;
    }
    Some(text.to_string())
}
