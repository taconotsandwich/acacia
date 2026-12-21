//! Cross-crate engine plumbing for windowing that sits outside the game script API.

use crate::WindowDescriptor;
use crate::cursor::{PointerCapabilities, UnsupportedPointerOperation};

/// Validate pointer-related window descriptor flags against platform capabilities.
pub fn validate_window_descriptor_pointer(
    descriptor: &WindowDescriptor,
    capabilities: PointerCapabilities,
) -> Result<(), UnsupportedPointerOperation> {
    descriptor.validate_pointer(capabilities)
}
