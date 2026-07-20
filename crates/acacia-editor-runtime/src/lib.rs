#[cfg(feature = "editor-package-acacia-editor")]
mod full;

#[cfg(feature = "editor-package-acacia-editor")]
pub use full::*;

#[cfg(not(feature = "editor-package-acacia-editor"))]
#[derive(Clone, Debug, Default)]
pub struct RuntimePlayBackend;

#[cfg(not(feature = "editor-package-acacia-editor"))]
impl RuntimePlayBackend {
    pub fn new() -> Self {
        Self
    }
}
