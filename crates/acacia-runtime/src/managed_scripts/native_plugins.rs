use acacia_app::App;

/// Load each configured native C-ABI plugin dylib from the data dir and, if a
/// file watcher could be created, start watching it for hot-reload.
///
/// Each `load_dylib_plugin` call notifies the scripting host's DllImport
/// resolver via the `PluginLibraryNotifier` resource installed by
/// `load_native_scripts`. A failed watcher does not block plugin loading; the
/// plugins are still loaded, just without hot-reload. The `DylibWatcher`
/// resource is only inserted when at least one watcher exists, which is what
/// makes `App::process_lib_reloads` live.
pub(crate) fn load_native_plugins(
    app: &mut App,
    data_dir: &std::path::Path,
    plugins: &std::collections::HashMap<String, String>,
) -> Result<(), String> {
    if plugins.is_empty() {
        return Ok(());
    }

    let mut watcher = match acacia_dylib::LibWatcher::new() {
        Ok(watcher) => Some(watcher),
        Err(err) => {
            tracing::warn!(
                "failed to start native plugin watcher; loading without hot-reload: {err}"
            );
            None
        }
    };

    let mut failures = Vec::new();
    for (name, rel_path) in plugins {
        let path = data_dir.join(rel_path);
        match app.load_dylib_plugin(&path) {
            Ok(loaded) => {
                tracing::info!("loaded native plugin '{loaded}' from {}", path.display());
                // A Rust-script-bearing plugin must never be hot-reloaded in v1: the
                // host registry holds raw thunk pointers into the library and every
                // attached instance is a blob column whose drop/callback thunks live
                // there, so a reload that dlclose'd it would leave them all dangling.
                // Skip watching it; its scripts are wired once at boot and stay put.
                if crate::rust_scripts::plugin_bears_scripts(app, &loaded) {
                    tracing::info!(
                        "native plugin '{loaded}' carries Rust scripts; hot-reload disabled for it"
                    );
                } else if let Some(watcher) = watcher.as_mut() {
                    if let Err(err) = watcher.watch(&loaded, &path) {
                        tracing::warn!("failed to watch native plugin '{loaded}': {err}");
                    }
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

    if let Some(watcher) = watcher {
        app.world
            .insert_resource(acacia_app::app::DylibWatcher(watcher));
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

/// Register RELEASE static-linked native plugins with the scripting host.
///
/// Unlike `load_native_plugins`, there is nothing to `dlopen`: the plugin
/// archives were force-linked into the host executable by the CLI, so each
/// name is registered under the `@main` sentinel and resolved out of the host
/// process by the C# DllImport resolver.
pub(crate) fn register_static_native_plugins(app: &App, names: &[String]) {
    for name in names {
        app.register_static_native_plugin(name);
        tracing::info!("registered static native plugin '{name}'");
    }
}
