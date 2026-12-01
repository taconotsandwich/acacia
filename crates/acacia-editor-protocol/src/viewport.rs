use serde::{Deserialize, Serialize};

/// Authoring snap preferences, shared by the managed and Rust editor APIs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapSettings {
    pub enabled: bool,
    pub move_step: f32,
    pub rotate_degrees: f32,
    pub scale_step: f32,
}

impl Default for SnapSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            move_step: 1.0,
            rotate_degrees: 15.0,
            scale_step: 0.1,
        }
    }
}

/// Button associated with a tool event. Hover has no button; a captured
/// drag and its release keep the button that initiated the gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(i32)]
#[serde(rename_all = "camelCase")]
pub enum ToolPointerButton {
    None = 0,
    Primary = 1,
    Secondary = 2,
    Middle = 3,
}

/// What a viewport tool did with an input event. A captured pointer goes to
/// the tool alone until it is released.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolResponse {
    #[default]
    Ignored,
    Handled,
    Captured,
}

/// The pointer phase of the button offered to the active viewport tool. `Drag`
/// is a move while the tool holds pointer capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolPointerPhase {
    Down,
    Move,
    Drag,
    Up,
}

/// Modifier keys held during a viewport tool event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ToolModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub meta: bool,
}

impl ToolModifiers {
    /// Packs the held modifiers into the managed interop bitmask.
    pub const fn bits(self) -> i32 {
        (self.shift as i32) | ((self.control as i32) << 1) | ((self.alt as i32) << 2) | ((self.meta as i32) << 3)
    }
}

/// A pointer event in the world viewport: panel coordinates and the world ray under them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolPointerEvent {
    pub phase: ToolPointerPhase,
    pub button: ToolPointerButton,
    pub modifiers: ToolModifiers,
    pub position: [f32; 2],
    pub ray_origin: [f32; 3],
    pub ray_direction: [f32; 3],
    pub view_projection: [f32; 16],
    pub view_size: [f32; 2],
}
