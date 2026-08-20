use acacia_ecs::Resource;

/// Cursor rendering mode.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorMode {
    /// Use hardware cursor (OS composites at monitor refresh rate).
    Auto = 0,
    /// Render cursor as a screen-space sprite (engine draws it).
    ForceSoftware = 1,
}

impl CursorMode {
    /// Convert from a raw `u8`, defaulting to [`CursorMode::Auto`] for unknown values.
    pub fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::Auto,
            1 => Self::ForceSoftware,
            _ => Self::Auto,
        }
    }
}

/// Cursor lock mode.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorLockMode {
    None = 0,
    Locked = 1,
    Confined = 2,
}

impl CursorLockMode {
    /// Convert from a raw `u8`, defaulting to [`CursorLockMode::None`] for unknown values.
    pub fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::None,
            1 => Self::Locked,
            2 => Self::Confined,
            _ => Self::None,
        }
    }
}

/// Tracks the current custom cursor state. Updated by FFI, consumed by winit.
pub struct CursorState {
    /// Runtime texture handle (0 = default OS cursor).
    pub texture_handle: u64,
    /// Hotspot offset in pixel coordinates from top-left.
    pub hotspot: (f32, f32),
    /// Rendering mode.
    pub mode: CursorMode,
    /// Lock mode.
    pub lock_mode: CursorLockMode,
    /// Whether the state has changed since last consumed.
    pub dirty: bool,
    /// Whether the cursor should be visible.
    pub visible: bool,
}

impl CursorState {
    pub fn new() -> Self {
        Self {
            texture_handle: 0,
            hotspot: (0.0, 0.0),
            mode: CursorMode::Auto,
            lock_mode: CursorLockMode::None,
            dirty: false,
            visible: true,
        }
    }

    /// Set a custom cursor texture with hotspot and rendering mode.
    pub fn set_custom(&mut self, texture_handle: u64, hotspot_x: f32, hotspot_y: f32, mode: u8) {
        self.texture_handle = texture_handle;
        self.hotspot = (hotspot_x, hotspot_y);
        self.mode = CursorMode::from_u8(mode);
        self.dirty = true;
    }

    /// Reset to the default OS cursor.
    pub fn reset(&mut self) {
        self.texture_handle = 0;
        self.hotspot = (0.0, 0.0);
        self.mode = CursorMode::Auto;
        self.dirty = true;
    }
}

impl Default for CursorState {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for CursorState {}

#[cfg(test)]
#[path = "tests/cursor/mod.rs"]
mod tests;
