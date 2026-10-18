use acacia_input_core::pointer::{PointerAction, PointerCapabilities, PointerOperation};

/// The pointer operations this backend applies on the platform it was built
/// for.
pub const fn capabilities() -> PointerCapabilities {
    let desktop_pointer = !cfg!(any(target_os = "ios", target_os = "android"));
    PointerCapabilities {
        visibility: desktop_pointer,
        icons: desktop_pointer,
        locked: desktop_pointer,
        confined: desktop_pointer && !cfg!(any(target_os = "macos", target_arch = "wasm32")),
        click_through: desktop_pointer && !cfg!(target_arch = "wasm32"),
        // CursorState stores image requests, but this backend does not yet
        // upload or render them. Do not advertise an unimplemented operation.
        custom_images: false,
    }
}

pub(crate) fn apply(
    capabilities: PointerCapabilities,
    operation: PointerOperation,
    native: impl FnOnce() -> Result<(), winit::error::ExternalError>,
) -> Result<(), String> {
    match capabilities
        .action(operation)
        .map_err(|error| error.to_string())?
    {
        PointerAction::Unchanged => Ok(()),
        PointerAction::Apply => native().map_err(|error| error.to_string()),
    }
}

#[cfg(test)]
#[path = "tests/pointer/mod.rs"]
mod tests;
