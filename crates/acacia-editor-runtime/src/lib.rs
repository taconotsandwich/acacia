#[cfg(feature = "editor-package-acacia-editor")]
mod full;

#[cfg(feature = "editor-package-acacia-editor")]
pub use full::*;

#[cfg(not(feature = "editor-package-acacia-editor"))]
#[derive(Clone, Debug)]
pub struct RuntimeUiCanvasSnapshot {
    pub node_id: uuid::Uuid,
}

#[cfg(not(feature = "editor-package-acacia-editor"))]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuntimeInputDebugState {
    pub keyboard_down: Vec<String>,
    pub keyboard_held: Vec<String>,
    pub keyboard_up: Vec<String>,
    pub keyboard_text: String,
    pub mouse_down: Vec<String>,
    pub mouse_held: Vec<String>,
    pub mouse_up: Vec<String>,
    pub mouse_position: [f32; 2],
    pub mouse_delta: [f32; 2],
    pub pending_events: usize,
}

#[cfg(not(feature = "editor-package-acacia-editor"))]
#[derive(Clone, Debug, Default)]
pub struct RuntimePlayBackend;

#[cfg(not(feature = "editor-package-acacia-editor"))]
impl RuntimePlayBackend {
    pub fn new() -> Self {
        Self
    }
}
