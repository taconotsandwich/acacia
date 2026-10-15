use acacia_app::App;
use acacia_ecs::Resource;

use crate::AppBootInfo;

pub use linkme;

/// Capture host tracing events for an application-owned console.
pub fn subscribe_logs(
    sender: acacia_console::LogCollectorSender,
) -> acacia_console::ConsoleLogSubscription {
    crate::logging::subscribe_logs(sender)
}

/// Services linked into an authored application's normal runtime host.
/// Installation runs on the host thread after project assets and settings are
/// available, before native script access is resolved or the startup world loads.
pub struct ApplicationPlugin {
    pub name: &'static str,
    pub install: fn(&mut App, &AppBootInfo) -> Result<(), String>,
}

#[linkme::distributed_slice]
pub static APPLICATION_PLUGINS: [ApplicationPlugin];

struct InstalledApplicationPlugins;
impl Resource for InstalledApplicationPlugins {}

pub(crate) fn install(app: &mut App, info: &AppBootInfo) -> Result<(), String> {
    install_plugins(app, info, &APPLICATION_PLUGINS)
}

fn install_plugins(
    app: &mut App,
    info: &AppBootInfo,
    plugins: &[ApplicationPlugin],
) -> Result<(), String> {
    if app
        .world
        .get_resource::<InstalledApplicationPlugins>()
        .is_some()
    {
        return Ok(());
    }
    let mut plugins: Vec<_> = plugins.iter().collect();
    plugins.sort_unstable_by_key(|plugin| plugin.name);
    for pair in plugins.windows(2) {
        if pair[0].name == pair[1].name {
            return Err(format!(
                "application service '{}' is registered twice",
                pair[0].name
            ));
        }
    }
    for plugin in plugins {
        (plugin.install)(app, info)
            .map_err(|error| format!("application service '{}': {error}", plugin.name))?;
    }
    app.add_resource(InstalledApplicationPlugins);
    Ok(())
}

#[cfg(test)]
#[path = "tests/application/mod.rs"]
mod tests;
