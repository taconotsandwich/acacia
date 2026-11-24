use acacia_window::{WindowKeyModifiers, WindowKeyPress};

/// Presses already handled by a higher-priority keyboard scope this frame.
#[derive(Default)]
pub(crate) struct KeyClaims(Vec<WindowKeyPress>);

impl KeyClaims {
    pub(crate) fn claim(&mut self, press: &WindowKeyPress) {
        self.0.push(press.clone());
    }

    pub(crate) fn contains(&self, path: &str, modifiers: WindowKeyModifiers) -> bool {
        self.0
            .iter()
            .any(|press| press.control_path == path && press.modifiers == modifiers)
    }

    #[cfg(feature = "editor-package-acacia-graph")]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
