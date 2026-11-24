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
        custom_images: desktop_pointer,
    }
}

/// The platform cursor a picture becomes. The picture was checked when it was
/// built, so a refusal here is the platform's own and is reported as one.
pub(crate) fn cursor_source(
    image: &acacia_window::WindowCursorImage,
) -> Result<winit::window::CustomCursorSource, winit::window::BadImage> {
    winit::window::CustomCursor::from_rgba(
        image.rgba.to_vec(),
        image.width,
        image.height,
        image.hotspot[0],
        image.hotspot[1],
    )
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

pub(crate) fn apply_grab(
    capabilities: PointerCapabilities,
    mode: acacia_app::CursorLockMode,
    mut native: impl FnMut(acacia_app::CursorLockMode) -> Result<(), winit::error::ExternalError>,
) -> acacia_app::CursorLockMode {
    use acacia_app::CursorLockMode::{Confined, Locked, None};
    let attempts: &[acacia_app::CursorLockMode] = match mode {
        Locked => &[Locked, Confined, None],
        Confined => &[Confined, None],
        None => &[None],
    };
    for &attempt in attempts {
        match capabilities.action(acacia_window::pointer_grab(attempt)) {
            Ok(PointerAction::Unchanged) => return attempt,
            Ok(PointerAction::Apply) if native(attempt).is_ok() => return attempt,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
#[path = "tests/pointer/mod.rs"]
mod tests;
