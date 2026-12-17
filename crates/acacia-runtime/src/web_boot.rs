//! Target-independent steps of the web boot: the ownership hand-off around the
//! boot closure, the scripting-off metadata check and the canvas id check.
//!
//! They hold no browser state, so the host test build compiles and tests them;
//! `web.rs` calls them on wasm32.

use acacia_app::App;

use crate::RuntimeError;

/// Runs `boot` against `app` and returns the app with the boot's value. A
/// failed boot shuts the app down before it returns, and a shutdown that fails
/// too is reported with the boot error.
pub(crate) fn run_owned_web_boot<T>(
    mut app: App,
    boot: impl FnOnce(&mut App) -> Result<T, RuntimeError>,
) -> Result<(App, T), RuntimeError> {
    match boot(&mut app) {
        Ok(value) => Ok((app, value)),
        Err(boot) => match app.shutdown() {
            Ok(()) => Err(boot),
            Err(shutdown) => Err(RuntimeError::WebBootAndShutdown {
                boot: Box::new(boot),
                shutdown,
            }),
        },
    }
}

/// A web build without the `scripting` feature has no managed host to take
/// script metadata, so boot data that carries some is rejected.
#[cfg(not(feature = "scripting"))]
pub(crate) fn reject_script_metadata_without_scripting(has_script_metadata: bool) -> Result<(), RuntimeError> {
    if has_script_metadata {
        return Err(RuntimeError::Web(
            "web script metadata requires the `scripting` feature".to_string(),
        ));
    }
    Ok(())
}

/// Only ASCII whitespace blanks a canvas id; any other character, a no-break
/// space included, is looked up verbatim in the DOM.
pub(crate) fn canvas_id_is_blank(id: &str) -> bool {
    id.trim_ascii().is_empty()
}

#[cfg(test)]
#[path = "tests/web_boot/mod.rs"]
mod tests;
