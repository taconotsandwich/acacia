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
mod tests {
    use super::*;

    #[test]
    fn new_returns_defaults() {
        let state = CursorState::new();
        assert_eq!(state.texture_handle, 0);
        assert_eq!(state.hotspot, (0.0, 0.0));
        assert_eq!(state.mode, CursorMode::Auto);
        assert_eq!(state.lock_mode, CursorLockMode::None);
        assert!(!state.dirty);
        assert!(state.visible);
    }

    #[test]
    fn set_custom_updates_fields_and_marks_dirty() {
        let mut state = CursorState::new();
        state.set_custom(42, 10.0, 20.0, 1);
        assert_eq!(state.texture_handle, 42);
        assert_eq!(state.hotspot, (10.0, 20.0));
        assert_eq!(state.mode, CursorMode::ForceSoftware);
        assert!(state.dirty);
    }

    #[test]
    fn reset_restores_defaults_and_marks_dirty() {
        let mut state = CursorState::new();
        state.set_custom(42, 10.0, 20.0, 1);
        state.dirty = false;
        state.reset();
        assert_eq!(state.texture_handle, 0);
        assert_eq!(state.hotspot, (0.0, 0.0));
        assert_eq!(state.mode, CursorMode::Auto);
        assert!(state.dirty);
    }

    #[test]
    fn cursor_mode_from_u8() {
        assert_eq!(CursorMode::from_u8(0), CursorMode::Auto);
        assert_eq!(CursorMode::from_u8(1), CursorMode::ForceSoftware);
        assert_eq!(CursorMode::from_u8(255), CursorMode::Auto);
    }

    #[test]
    fn cursor_lock_mode_from_u8() {
        assert_eq!(CursorLockMode::from_u8(0), CursorLockMode::None);
        assert_eq!(CursorLockMode::from_u8(1), CursorLockMode::Locked);
        assert_eq!(CursorLockMode::from_u8(2), CursorLockMode::Confined);
        assert_eq!(CursorLockMode::from_u8(255), CursorLockMode::None);
    }

    #[test]
    fn set_custom_with_zero_handle_acts_as_reset_texture() {
        let mut state = CursorState::new();
        state.set_custom(42, 10.0, 20.0, 0);
        state.dirty = false;
        state.set_custom(0, 0.0, 0.0, 0);
        assert_eq!(state.texture_handle, 0);
        assert!(state.dirty);
    }

    #[test]
    fn dirty_flag_not_set_on_construction() {
        let state = CursorState::default();
        assert!(!state.dirty);
    }
}
