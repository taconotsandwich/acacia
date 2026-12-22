//! Cross-crate engine plumbing for windowing that sits outside the game script API.

use crate::WindowDescriptor;
use crate::cursor::{PointerCapabilities, UnsupportedPointerOperation};
pub use crate::player::{apply_player_settings, player_window_descriptor, record_primary_pointer, reset_player_cursor};

/// Validate pointer-related window descriptor flags against platform capabilities.
pub fn validate_window_descriptor_pointer(
    descriptor: &WindowDescriptor,
    capabilities: PointerCapabilities,
) -> Result<(), UnsupportedPointerOperation> {
    descriptor.validate_pointer(capabilities)
}
