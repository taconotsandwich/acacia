use acacia_app::App;
use acacia_ecs::Resource;

use crate::AppBootInfo;

pub use linkme;

/// Capture host tracing events for an application-owned console.
pub fn subscribe_logs(sender: acacia_console::LogCollectorSender) -> acacia_console::ConsoleLogSubscription {
    crate::logging::subscribe_logs(sender)
}

/// Error installing linked [`ApplicationPlugin`] services.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ApplicationPluginError {
    #[error("application service '{name}' is registered twice")]
    Duplicate { name: &'static str },
    #[error("application service '{name}': {source}")]
    Install {
        name: &'static str,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

/// Callback installing an authored application's host services during boot.
pub type ApplicationPluginInstall = fn(&mut App, &AppBootInfo) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;

/// Services linked into an authored application's normal runtime host.
/// Installation runs on the host thread after project assets and settings are
/// available, before native script access is resolved or the startup world loads.
pub struct ApplicationPlugin {
    pub name: &'static str,
    pub install: ApplicationPluginInstall,
}

#[linkme::distributed_slice]
pub static APPLICATION_PLUGINS: [ApplicationPlugin];

struct InstalledApplicationPlugins;
impl Resource for InstalledApplicationPlugins {}

pub(crate) fn install(app: &mut App, info: &AppBootInfo) -> Result<(), ApplicationPluginError> {
    install_plugins(app, info, &APPLICATION_PLUGINS)
}

fn install_plugins(
    app: &mut App,
    info: &AppBootInfo,
    plugins: &[ApplicationPlugin],
) -> Result<(), ApplicationPluginError> {
    if app.world.get_resource::<InstalledApplicationPlugins>().is_some() {
        return Ok(());
    }
    let mut plugins: Vec<_> = plugins.iter().collect();
    plugins.sort_unstable_by_key(|plugin| plugin.name);
    for pair in plugins.windows(2) {
        if pair[0].name == pair[1].name {
            return Err(ApplicationPluginError::Duplicate { name: pair[0].name });
        }
    }
    for plugin in plugins {
        (plugin.install)(app, info).map_err(|source| ApplicationPluginError::Install {
            name: plugin.name,
            source,
        })?;
    }
    app.add_resource(InstalledApplicationPlugins);
    Ok(())
}

#[cfg(test)]
#[path = "tests/application/mod.rs"]
mod tests;
