use acacia_core::Resource;

/// Screen resolution in physical pixels.
///
/// Window/runtime layers update this resource before render systems derive
/// camera, UI, or post-process view state from the current target size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScreenSize {
    pub width: u32,
    pub height: u32,
}

impl Resource for ScreenSize {}
