//! The native plugins the open project opted in to the editor process.

use std::{collections::BTreeMap, path::PathBuf};

use acacia_dylib::FunctionRegistry;
use acacia_editor::state::ConsoleEntry;
use acacia_project::native_plugins::editor_native::{EditorNativeImage, EditorNativePlugin};

use super::EditorServices;

struct RunningPlugin {
    /// The name the plugin declares, which the registry knows it by.
    name: String,
    library: PathBuf,
}

/// The running plugins, by project key.
#[derive(Default)]
pub(crate) struct NativePlugins {
    registry: FunctionRegistry,
    running: BTreeMap<String, RunningPlugin>,
}

impl NativePlugins {
    /// Run exactly the `wanted` plugins, and return what went wrong. A plugin whose
    /// library is the same keeps running through the reload, with its state. The
    /// others unload before any new one loads, so two copies of a plugin never
    /// run at once. A plugin that fails to load stays out until the next reload.
    /// Each library in `wanted` loads as trusted code: it must be one of the open
    /// project's own plugins, as its [`EditorNativeImage`] names them.
    pub(crate) fn replace(&mut self, wanted: &[EditorNativePlugin]) -> Vec<String> {
        let mut failures = Vec::new();
        let retired: Vec<String> = self
            .running
            .iter()
            .rev()
            .filter(|(key, plugin)| {
                !wanted
                    .iter()
                    .any(|next| &next.key == *key && next.library == plugin.library)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in retired {
            let Some(plugin) = self.running.remove(&key) else {
                continue;
            };
            if let Err(error) = self.registry.unload(&plugin.name) {
                failures.push(format!("The native plugin '{key}' did not unload: {error}"));
            }
        }
        for plugin in wanted {
            if self.running.contains_key(&plugin.key) {
                continue;
            }
            // SAFETY: `wanted` names the open project's own plugins (see the doc
            // above), which the editor trusts as it trusts the project's editor
            // scripts.
            match unsafe { self.registry.load(&plugin.library) } {
                Ok(library) => {
                    self.running.insert(
                        plugin.key.clone(),
                        RunningPlugin {
                            name: library.metadata().name.clone(),
                            library: plugin.library.clone(),
                        },
                    );
                }
                Err(error) => failures.push(format!(
                    "The native plugin '{}' did not load: {error}",
                    plugin.key
                )),
            }
        }
        failures
    }

    /// The running plugins' project keys and libraries.
    #[cfg(test)]
    pub(crate) fn libraries(&self) -> impl Iterator<Item = (&str, &std::path::Path)> {
        self.running
            .iter()
            .map(|(key, plugin)| (key.as_str(), plugin.library.as_path()))
    }
}

impl EditorServices {
    /// Run what the open project's last plugin build published. Only call this
    /// while no editor code is running: the old code has stopped, and the new
    /// code has not started. An image that does not match the project is
    /// reported, and no plugins run until the next build.
    pub(super) fn replace_native_plugins(&self) {
        let image = self
            .project_root()
            .map_or(Ok(None), |project| EditorNativeImage::load(&project));
        let wanted = match image {
            Ok(image) => image.map_or_else(Vec::new, |image| image.plugins),
            Err(error) => {
                self.report_native_plugin_failure(error);
                Vec::new()
            }
        };
        self.apply_native_plugins(&wanted);
    }

    pub(super) fn stop_native_plugins(&self) {
        self.apply_native_plugins(&[]);
    }

    fn apply_native_plugins(&self, wanted: &[EditorNativePlugin]) {
        let failures = self.native_plugins.borrow_mut().replace(wanted);
        for failure in failures {
            self.report_native_plugin_failure(failure);
        }
    }

    fn report_native_plugin_failure(&self, failure: String) {
        self.session
            .borrow_mut()
            .push_console_entry(ConsoleEntry::error(failure, "native plugins"));
    }
}

#[cfg(test)]
#[path = "../tests/editor_services/native_plugins.rs"]
mod tests;
