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
mod tests {
    use super::*;

    struct Service(usize);
    impl Resource for Service {}

    fn info() -> AppBootInfo {
        AppBootInfo {
            data_dir: std::env::temp_dir().join("application-plugin-test"),
            startup_world: None,
            startup_node_bin: None,
            engine_identity: crate::RuntimeConfig::default().engine_identity,
            engine_packages: vec!["acacia-core".to_owned()],
        }
    }

    #[test]
    fn services_are_owned_by_each_application_and_installed_once() {
        let plugins = [ApplicationPlugin {
            name: "counter",
            install: |app, _| {
                assert!(app.world.get_resource::<Service>().is_none());
                app.add_resource(Service(0));
                Ok(())
            },
        }];
        let mut first = App::new();
        let mut second = App::new();
        install_plugins(&mut first, &info(), &plugins).unwrap();
        first.world.resource_mut::<Service>().0 = 7;
        install_plugins(&mut first, &info(), &plugins).unwrap();
        install_plugins(&mut second, &info(), &plugins).unwrap();
        assert_eq!(first.world.resource::<Service>().0, 7);
        assert_eq!(second.world.resource::<Service>().0, 0);
    }

    #[test]
    fn failed_service_installation_stops_boot_with_its_cause() {
        let plugins = [ApplicationPlugin {
            name: "editor",
            install: |_, _| Err("project is already open".to_owned()),
        }];
        let mut app = App::new();
        let error = install_plugins(&mut app, &info(), &plugins).unwrap_err();
        assert!(error.contains("editor"));
        assert!(error.contains("project is already open"));
        assert!(app
            .world
            .get_resource::<InstalledApplicationPlugins>()
            .is_none());
    }
}
