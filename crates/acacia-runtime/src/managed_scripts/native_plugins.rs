#[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
use acacia_app::App;

/// Load each configured native C-ABI plugin dylib from the data dir.
///
/// Each `load_dylib_plugin` call notifies the scripting host's DllImport
/// resolver via the `PluginLibraryNotifier` resource installed by
/// `load_native_scripts`. Hot-reload builds also watch every reloadable plugin;
/// watcher failures abort startup instead of leaving a plugin loaded unwatched.
#[cfg(feature = "native-plugin-dylib")]
pub(crate) fn load_native_plugins(
    app: &mut App,
    data_dir: &std::path::Path,
    plugins: &std::collections::HashMap<String, String>,
) -> Result<(), String> {
    if plugins.is_empty() {
        return Ok(());
    }

    #[cfg(feature = "hot-reload")]
    let mut watcher = acacia_dylib::LibWatcher::new()
        .map_err(|error| format!("failed to start native plugin watcher: {error}"))?;
    #[cfg(feature = "hot-reload")]
    let mut watched_any = false;

    let mut failures = Vec::new();
    for (name, rel_path) in plugins {
        let path = data_dir.join(rel_path);
        match app.load_dylib_plugin(&path) {
            Ok(loaded) => {
                tracing::info!("loaded native plugin '{loaded}' from {}", path.display());
                #[cfg(feature = "scripting-rs")]
                if crate::NativeScriptHost::plugin_bears_scripts(app, &loaded) {
                    tracing::info!(
                        "native plugin '{loaded}' carries Rust scripts; hot-reload disabled for it"
                    );
                    continue;
                }
                #[cfg(feature = "hot-reload")]
                if let Err(error) = watcher.watch(&loaded, &path) {
                    let mut message = format!("failed to watch native plugin '{loaded}': {error}");
                    if let Err(unload_error) = app.unload_native_plugin(&loaded) {
                        message.push_str(&format!(
                            "; failed to unload the unwatched plugin: {unload_error}"
                        ));
                    }
                    tracing::warn!("{message}");
                    failures.push(message);
                    continue;
                }
                #[cfg(feature = "hot-reload")]
                {
                    watched_any = true;
                }
            }
            Err(err) => {
                let error = format!(
                    "failed to load native plugin '{name}' from {}: {err}",
                    path.display()
                );
                tracing::warn!("{error}");
                failures.push(error);
            }
        }
    }

    #[cfg(feature = "hot-reload")]
    if watched_any {
        app.world
            .insert_resource(acacia_app::app::DylibWatcher(watcher));
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

/// Register release-embedded native plugins with the scripting host.
///
/// Unlike `load_native_plugins`, there is nothing to `dlopen`: the plugin is a
/// dependency in the host cargo graph, so each name is resolved from `@main`.
#[cfg(feature = "native-plugin-embedded")]
pub(crate) fn register_embedded_native_plugins(app: &App, names: &[String]) {
    for name in names {
        app.register_embedded_native_plugin(name);
        tracing::info!("registered embedded native plugin '{name}'");
    }
}
