//! Target-independent steps of the web boot: the launch values and the ownership
//! hand-off around the boot closure, the scripting-off metadata check and the
//! canvas id check.
//!
//! They hold no browser state, so the host test build compiles and tests them;
//! `web.rs` calls them on wasm32.

use acacia_app::engine::{LaunchKey, LaunchValuesState};
use acacia_app::{App, LaunchValues};

use crate::RuntimeError;
use crate::launch::print_published;

/// Runs `boot` against an app that holds `values` already, and under them the
/// `packed` ones of the build, so every plugin it adds finds both. With
/// `prints_published` the app prints each launch value it publishes as one
/// line, at the end of the frame or, for one still waiting then, as it shuts
/// down. Without it the values stay in the world.
pub(crate) fn boot_web_app<T>(
    packed: &[(LaunchKey, String)],
    mut values: LaunchValues,
    prints_published: bool,
    boot: impl FnOnce(&mut App) -> Result<T, RuntimeError>,
) -> Result<(App, T), RuntimeError> {
    LaunchValuesState::of_mut(&mut values).set_all_if_unset(packed.iter().cloned());
    let mut app = App::new();
    app.add_resource(values);
    // Hooks run in reverse order and end-of-frame systems in order, so
    // registering the one before boot and the other after it puts both behind
    // everything that can publish.
    if prints_published {
        app.add_shutdown_hook("published-launch-values", |world| {
            print_published(world);
            Ok(())
        });
    }
    let (mut app, value) = run_owned_web_boot(app, boot)?;
    if prints_published {
        app.schedule.add_frame_end_system(print_published);
    }
    Ok((app, value))
}

/// Runs `boot` against `app` and returns the app with the boot's value. A
/// failed boot shuts the app down before it returns, and a shutdown that fails
/// too is reported with the boot error.
fn run_owned_web_boot<T>(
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
