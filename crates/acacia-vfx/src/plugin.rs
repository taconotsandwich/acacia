//! Engine plugin entry point for the VFX subsystem.

/// Plugin that wires the particle subsystem into the engine.
///
/// This is a placeholder: later units implement the engine `Plugin` trait,
/// register components, and add simulation/render systems.
#[derive(Debug, Clone, Copy, Default)]
pub struct VfxPlugin;

impl VfxPlugin {
    /// Create a new [`VfxPlugin`].
    pub fn new() -> Self {
        Self
    }
}
