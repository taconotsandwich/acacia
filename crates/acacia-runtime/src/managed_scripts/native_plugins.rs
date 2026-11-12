#[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
use acacia_app::App;

/// Tell C#'s import resolver about the plugins already loaded, and any to come.
///
/// `assembly` has to reach the scripts' load context: see
/// `CoreClrHost::plugin_library_hooks`.
#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "scripting",
    any(feature = "native-plugin-dylib", feature = "native-plugin-embedded")
))]
pub(crate) fn connect_coreclr_plugin_imports(
    app: &mut App,
    host: &acacia_script_cs::hosting::bridge::CoreClrHost,
    assembly: &std::path::Path,
) -> Result<(), acacia_script_cs::hosting::runtime::ScriptingError> {
    let (register, unregister) = host.plugin_library_hooks(assembly)?;
    app.connect_plugin_library_notifier(acacia_app::app::PluginLibraryNotifier {
        register: Some(register),
        unregister: Some(unregister),
    });
    Ok(())
}

/// Load each configured native C-ABI plugin dylib from the data dir.
///
/// This runs before managed scripts start, so that a plugin is ready for the first
/// managed call into it. The scripting host hears about these plugins when it
/// connects. Hot-reload builds also watch every reloadable plugin; watcher failures
/// abort startup instead of leaving a plugin loaded unwatched.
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
        match app.load_dylib_plugin(name, &path) {
            Ok(loaded) => {
                tracing::info!("loaded native plugin '{loaded}' from {}", path.display());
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

/// Load the plugins linked into this executable, and register them with the
/// scripting host.
///
/// Unlike `load_native_plugins`, there is nothing to `dlopen`: the plugin is a
/// dependency in the host cargo graph, so each name is resolved from `@main`.
#[cfg(feature = "native-plugin-embedded")]
pub(crate) fn load_embedded_native_plugins(app: &mut App, names: &[String]) -> Result<(), String> {
    app.load_linked_native_plugins(names.iter().map(String::as_str))
        .map_err(|error| format!("failed to load an embedded native plugin: {error}"))?;
    for name in names {
        tracing::info!("registered embedded native plugin '{name}'");
    }
    Ok(())
}
