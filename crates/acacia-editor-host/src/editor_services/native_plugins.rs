//! The native plugins the open project opted in to the editor process.

use std::{collections::BTreeMap, path::PathBuf};

use acacia_dylib::FunctionRegistry;
use acacia_editor::state::ConsoleEntry;
use acacia_project::native_plugins::editor_native::{EditorNativeImage, EditorNativePlugin};

use super::EditorServices;
use crate::managed_editor::{ExtensionProvider, LoadedEditorDeclarations, NativeLibraries};

mod editor_service;

pub(crate) use editor_service::PluginCallbacks;
use editor_service::{LifecycleScope, offer};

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
    callbacks: PluginCallbacks,
}

impl NativePlugins {
    /// Run exactly the `wanted` plugins, and return what went wrong. A plugin whose
    /// library is the same keeps running through the reload, with its state. The
    /// others unload before any new one loads, so two copies of a plugin never
    /// run at once. A plugin that fails to load stays out until the next reload.
    /// Each library in `wanted` loads as trusted code: it must be one of the open
    /// project's own plugins, as its [`EditorNativeImage`] names them.
    pub(crate) fn replace(&mut self, wanted: &[EditorNativePlugin]) -> Vec<String> {
        offer();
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
            // Nothing can reach the plugin once its `unload` runs.
            self.callbacks.forget(&key);
            let _unloading = LifecycleScope::unloading();
            if let Err(error) = self.registry.unload(&plugin.name) {
                failures.push(format!("The native plugin '{key}' did not unload: {error}"));
            }
        }
        for plugin in wanted {
            if self.running.contains_key(&plugin.key) {
                continue;
            }
            let _loading = LifecycleScope::loading(&plugin.key, &self.callbacks);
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
                Err(error) => {
                    self.callbacks.forget(&plugin.key);
                    failures.push(format!(
                        "The native plugin '{}' did not load: {error}",
                        plugin.key
                    ));
                }
            }
        }
        failures
    }

    pub(crate) fn callbacks(&self) -> PluginCallbacks {
        self.callbacks.clone()
    }

    /// What C# imports each running plugin from.
    fn libraries(&self) -> NativeLibraries {
        self.running
            .iter()
            .map(|(key, plugin)| (key.clone(), plugin.library.to_string_lossy().into_owned()))
            .collect()
    }
}

impl EditorServices {
    /// Run what the open project's last plugin build published. Only call this
    /// while no editor code is running: the old code has stopped, and the new
    /// code has not started. An image that does not match the project is
    /// reported, and no plugins run until the next build.
    pub(super) fn replace_native_plugins(&self) -> NativeLibraries {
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
        self.native_plugins.borrow().libraries()
    }

    pub(super) fn stop_native_plugins(&self) {
        self.apply_native_plugins(&[]);
    }

    /// Add the commands the running plugins registered. One that clashes with other
    /// editor code is reported and left out, and the rest still install: the new
    /// code is already running by now, so a clash cannot bring the old code back.
    pub(super) fn add_native_commands(&self, loaded: &mut LoadedEditorDeclarations) {
        for document in self.native_plugins.borrow().callbacks.command_documents() {
            let native =
                LoadedEditorDeclarations::from_provider(document, ExtensionProvider::Native);
            if let Err(error) = loaded.append(native, "editor extensions", "native plugins") {
                self.report_native_plugin_failure(format!(
                    "A native plugin's command was left out: {error}"
                ));
            }
        }
    }

    pub(super) fn native_command_available(&self, id: &str) -> Result<(), String> {
        if self.native_plugins.borrow().callbacks.has_command(id) {
            Ok(())
        } else {
            Err(format!(
                "The native plugin that added the editor command '{id}' has unloaded."
            ))
        }
    }

    pub(super) fn run_native_command(&self, id: &str) -> Result<(), String> {
        let callbacks = self.native_plugins.borrow().callbacks();
        if callbacks.run(id) {
            Ok(())
        } else {
            Err(format!(
                "The native plugin that added the editor command '{id}' has unloaded."
            ))
        }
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
