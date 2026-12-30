use acacia_core::Resource;

/// Screen resolution in physical pixels.
///
/// Window/runtime layers update this resource before render systems derive
/// camera, UI, or post-process view state from the current target size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScreenSize {
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl ScreenSize {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    pub const fn width(&self) -> u32 {
        self.width
    }

    pub const fn height(&self) -> u32 {
        self.height
    }
}

impl Resource for ScreenSize {}
