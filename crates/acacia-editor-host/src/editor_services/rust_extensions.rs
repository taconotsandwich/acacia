use std::{
    cell::RefCell,
    collections::BTreeSet,
    rc::{Rc, Weak},
};

use serde_json::Value;

pub(super) mod persistence;

use super::EditorServices;
use crate::{
    builds::BuildStage,
    editor_events::{EditorCode, EditorEvent, PlayModeHook},
    import_watcher::ImportedAssetChanges,
    managed_editor::{ExtensionProvider, ManagedEditorDeclarations, RustEditor},
};

impl EditorServices {
    /// The running Rust code behind `provider`.
    pub(crate) fn rust_editor(&self, provider: ExtensionProvider) -> Option<RustEditor> {
        match provider {
            ExtensionProvider::CoreClr | ExtensionProvider::Native => None,
            ExtensionProvider::Rust => self.rust_editor.borrow().clone().map(RustEditor::Image),
            ExtensionProvider::Linked => self
                .linked_editor
                .as_ref()
                .filter(|linked| linked.is_running())
                .map(|linked| RustEditor::Linked(Rc::clone(linked))),
        }
    }

    /// The Rust providers with running code, package editors first.
    pub(crate) fn rust_providers(&self) -> Vec<ExtensionProvider> {
        ExtensionProvider::RUST
            .into_iter()
            .filter(|provider| self.rust_editor(*provider).is_some())
            .collect()
    }

    pub(crate) fn call_rust_editor(
        &self,
        provider: ExtensionProvider,
        operation: &str,
        arguments: Value,
    ) -> Result<Value, String> {
        let editor = self.rust_editor(provider).ok_or(match provider {
            ExtensionProvider::Linked => "No package editor session is running",
            _ => "No Rust editor image is loaded",
        })?;
        editor.call(operation, arguments)
    }

    /// What the package editors the open project runs declare, for the next
    /// extension load. An editor that links no package editors runs none.
    pub(super) fn linked_declarations(
        &self,
    ) -> Result<
        crate::managed_editor::LinkedDeclarations,
        crate::managed_editor::ManagedEditorLoadError,
    > {
        match &self.linked_editor {
            Some(linked) => crate::managed_editor::LinkedDeclarations::of(
                linked.as_ref(),
                self.project_linked_plugins(linked.as_ref()),
            ),
            None => Ok(Default::default()),
        }
    }

    /// The linked package editor plugins the open project runs: those of its
    /// enabled packages that this editor links. A package editor this build
    /// lacks is reported, and the project loads without it.
    pub(super) fn project_linked_plugins(
        &self,
        linked: &dyn acacia_editor_rs::LinkedEditors,
    ) -> BTreeSet<String> {
        let Some(project) = self.project_root() else {
            return BTreeSet::new();
        };
        let wanted = match crate::project_packages::editor_plugins_for_project(&project) {
            Ok(plugins) => plugins,
            Err(error) => {
                self.report_rust_result(Err(format!(
                    "The project's package editors are unavailable: {error}"
                )));
                return BTreeSet::new();
            }
        };
        let (active, missing) = linked_plugins(wanted, &linked.plugins());
        for plugin in missing {
            self.session.borrow_mut().push_console_entry(
                acacia_editor::state::ConsoleEntry::warn(
                    format!(
                        "The package editor '{plugin}' of an enabled package is not part of this editor build."
                    ),
                    "Rust editor extensions",
                ),
            );
        }
        active
    }

    /// The Rust code an install of `image` and the `linked` plugins runs,
    /// before either has started.
    pub(super) fn installed_rust_editors(
        &self,
        image: Option<&Rc<acacia_editor_rs::LoadedEditorImage>>,
        linked: &BTreeSet<String>,
    ) -> Vec<RustEditor> {
        let linked = self
            .linked_editor
            .as_ref()
            .filter(|_| !linked.is_empty())
            .map(|editors| RustEditor::Linked(Rc::clone(editors)));
        linked
            .into_iter()
            .chain(image.cloned().map(RustEditor::Image))
            .collect()
    }

    pub(super) fn prepare_rust_editor(
        &self,
        image: Option<&acacia_project::native_plugins::editor_image::EditorImage>,
        document: &ManagedEditorDeclarations,
    ) -> Result<Option<Rc<acacia_editor_rs::LoadedEditorImage>>, String> {
        let Some(image) = image else {
            return Ok(None);
        };
        // SAFETY: The editor builder publishes these immutable images with
        // the generated C ABI, excluding project game crates.
        let loaded = unsafe { acacia_editor_rs::LoadedEditorImage::load(&image.library) }?;
        let declarations = loaded.call("declarations", Value::Null, None)?;
        let declarations: ManagedEditorDeclarations =
            serde_json::from_value(declarations).map_err(|error| error.to_string())?;
        for hook in &declarations.hooks {
            if !document.hooks.contains(hook) {
                return Err("The Rust editor image does not match its declaration artifact".into());
            }
        }
        let sidecar =
            std::fs::read_to_string(&image.declarations).map_err(|error| error.to_string())?;
        if declarations
            != acacia_script_manifest::editor::parse_declarations(&sidecar)
                .map_err(|error| error.to_string())?
        {
            return Err("The Rust editor image does not match its declaration artifact".into());
        }
        Ok(Some(Rc::new(loaded)))
    }

    /// Start the `linked` package editors, then the project's `image`, each
    /// with the windows it last had.
    pub(super) fn replace_rust_editor(
        &self,
        image: Option<Rc<acacia_editor_rs::LoadedEditorImage>>,
        linked: &BTreeSet<String>,
        saved: Option<crate::managed_editor::WindowStateRead>,
    ) {
        self.shutdown_rust_editor();
        let project = self.project_root();
        let same_project = self.refresh_rust_window_storage();
        let mut reload = std::mem::take(&mut *self.rust_window_reload.borrow_mut());
        if let Some(editors) = self.linked_editor.as_ref().filter(|_| !linked.is_empty()) {
            let state = self.restore_rust_window_state(
                ExtensionProvider::Linked,
                same_project,
                reload
                    .remove(&ExtensionProvider::Linked)
                    .unwrap_or_default(),
                None,
            );
            // Set first: the windows it restores load their documents while
            // it starts.
            self.linked_plugins.borrow_mut().clone_from(linked);
            let result = editors.initialize(
                linked,
                project.as_deref(),
                &state,
                Box::new(crate::managed_editor::live_host::linked_dispatch),
            );
            if !editors.is_running() {
                self.linked_plugins.borrow_mut().clear();
            }
            self.report_rust_result(result);
        }
        if let Some(image) = image {
            let state = self.restore_rust_window_state(
                ExtensionProvider::Rust,
                same_project,
                reload.remove(&ExtensionProvider::Rust).unwrap_or_default(),
                saved,
            );
            *self.rust_editor.borrow_mut() = Some(Rc::clone(&image));
            // SAFETY: The process owns this callback for the entire editor
            // lifetime; it validates buffers and catches panics at the boundary.
            let host = unsafe {
                acacia_editor_rs::EditorHostCallback::new(
                    crate::managed_editor::live_host::rust_dispatch,
                )
            };
            let result = image.call(
                "initialize",
                serde_json::json!({"project": project, "state": state}),
                Some(host),
            );
            self.report_rust_result(result);
        }
    }

    /// Stop the project's image, then the package editors, saving the
    /// windows of each that a reload has not captured already.
    pub(super) fn shutdown_rust_editor(&self) {
        for provider in self.rust_providers().into_iter().rev() {
            let Some(editor) = self.rust_editor(provider) else {
                continue;
            };
            if !self.rust_window_reload.borrow().contains_key(&provider) {
                match editor.call("windowCapture", Value::Null) {
                    Ok(state) => {
                        self.report_rust_result(Ok(state["failures"].clone()));
                        self.persist_rust_window_state(provider, &state);
                    }
                    Err(error) => self.report_rust_result(Err(error)),
                }
            }
            let stopped = match &editor {
                RustEditor::Image(image) => image.call("shutdown", Value::Null, None),
                RustEditor::Linked(linked) => Ok(linked.shutdown()),
            };
            self.report_rust_result(stopped);
        }
        self.rust_editor.borrow_mut().take();
        self.linked_plugins.borrow_mut().clear();
        // The schemas' hooks reach editors that no longer run.
        #[cfg(feature = "editor-package-acacia-graph")]
        if let Ok(mut session) = self.session.try_borrow_mut() {
            session.replace_graph_schemas(Vec::new(), None);
        }
    }

    pub(super) fn retire_rust_editor_for_reload(
        &self,
    ) -> Result<(), crate::managed_editor::ManagedEditorLoadError> {
        self.retire_asset_previews();
        let providers = self.rust_providers();
        if providers.is_empty() {
            return Ok(());
        }
        for provider in providers {
            let state = self
                .call_rust_editor(provider, "windowCapture", Value::Null)
                .map_err(crate::managed_editor::ManagedEditorLoadError::Project)?;
            self.report_rust_result(Ok(state["failures"].clone()));
            self.persist_rust_window_state(provider, &state);
            self.rust_window_reload.borrow_mut().insert(provider, state);
        }
        self.editor_events.disconnect();
        self.render.set_extension_gizmos(None);
        self.shutdown_rust_editor();
        Ok(())
    }

    pub(super) fn report_rust_result(&self, result: Result<Value, String>) {
        let failures = strings(result).unwrap_or_else(|error| vec![error]);
        for failure in failures {
            self.session.borrow_mut().push_console_entry(
                acacia_editor::state::ConsoleEntry::error(failure, "Rust editor extensions"),
            );
        }
    }

    pub(super) fn connect_extension_events(&self) {
        let code = ExtensionEditorCode {
            coreclr: self.extension_invocations.borrow().uses_coreclr(),
            rust: self
                .rust_providers()
                .into_iter()
                .filter_map(|provider| self.rust_editor(provider))
                .collect(),
            native: self.native_plugins.borrow().callbacks(),
            session: Rc::downgrade(&self.session),
        };
        if code.coreclr || !code.rust.is_empty() || code.native.has_subscriptions() {
            self.editor_events
                .connect(Rc::new(code), &self.session.borrow());
        } else {
            self.editor_events.disconnect();
        }
    }
}

struct ExtensionEditorCode {
    coreclr: bool,
    /// The running Rust code, package editors first.
    rust: Vec<RustEditor>,
    native: super::native_plugins::PluginCallbacks,
    session: Weak<RefCell<acacia_editor::session::EditorSession>>,
}

/// Split the `wanted` plugins into those this editor links and those it lacks.
fn linked_plugins(
    wanted: BTreeSet<String>,
    linked: &BTreeSet<&str>,
) -> (BTreeSet<String>, BTreeSet<String>) {
    wanted
        .into_iter()
        .partition(|plugin| linked.contains(plugin.as_str()))
}

fn strings(value: Result<Value, String>) -> Result<Vec<String>, String> {
    serde_json::from_value(value?).map_err(|error| error.to_string())
}

impl ExtensionEditorCode {
    fn rust(&self, operation: &str, arguments: &Value, stop_on_failure: bool) -> Vec<String> {
        let mut failures = Vec::new();
        for editor in &self.rust {
            failures.extend(
                strings(editor.call(operation, arguments.clone()))
                    .unwrap_or_else(|error| vec![error]),
            );
            if stop_on_failure && !failures.is_empty() {
                break;
            }
        }
        failures
    }

    fn collect(
        &self,
        managed: impl FnOnce() -> Result<Vec<String>, String>,
        operation: &str,
        arguments: Value,
        stop_on_failure: bool,
    ) -> Result<Vec<String>, String> {
        let mut values = Vec::new();
        #[cfg(all(
            feature = "editor-package-acacia-rendering",
            feature = "editor-package-acacia-ui"
        ))]
        if self.coreclr {
            values.extend(managed().unwrap_or_else(|error| vec![error]));
        }
        #[cfg(not(all(
            feature = "editor-package-acacia-rendering",
            feature = "editor-package-acacia-ui"
        )))]
        let _ = managed;
        if stop_on_failure && !values.is_empty() {
            return Ok(values);
        }
        values.extend(self.rust(operation, &arguments, stop_on_failure));
        Ok(values)
    }
}

impl EditorCode for ExtensionEditorCode {
    fn run_hooks(&self, hook: PlayModeHook) -> Result<(), String> {
        let failures = self.collect(
            || {
                #[cfg(all(
                    feature = "editor-package-acacia-rendering",
                    feature = "editor-package-acacia-ui"
                ))]
                {
                    crate::editor_events::ManagedEditorCode
                        .run_hooks(hook)
                        .map(|()| Vec::new())
                }
                #[cfg(not(all(
                    feature = "editor-package-acacia-rendering",
                    feature = "editor-package-acacia-ui"
                )))]
                Ok(Vec::new())
            },
            "hooks",
            hook.name().into(),
            false,
        )?;
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("\n"))
        }
    }

    fn raise(&self, event: &EditorEvent) -> Result<(), String> {
        self.native.raise(event);
        let failures = self.collect(
            || {
                #[cfg(all(
                    feature = "editor-package-acacia-rendering",
                    feature = "editor-package-acacia-ui"
                ))]
                {
                    crate::editor_events::ManagedEditorCode
                        .raise(event)
                        .map(|()| Vec::new())
                }
                #[cfg(not(all(
                    feature = "editor-package-acacia-rendering",
                    feature = "editor-package-acacia-ui"
                )))]
                Ok(Vec::new())
            },
            "event",
            serde_json::from_str(&event.to_json()).map_err(|error| error.to_string())?,
            false,
        )?;
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("\n"))
        }
    }

    fn disabled_commands(&self) -> Result<Vec<String>, String> {
        let mut disabled = Vec::new();
        #[cfg(all(
            feature = "editor-package-acacia-rendering",
            feature = "editor-package-acacia-ui"
        ))]
        if self.coreclr {
            disabled.extend(crate::editor_events::ManagedEditorCode.disabled_commands()?);
        }
        for editor in &self.rust {
            let state = editor.call("disabledCommands", Value::Null)?;
            let commands = strings(Ok(state["disabled"].clone()))?;
            let failures = strings(Ok(state["failures"].clone()))?;
            if let Some(session) = self.session.upgrade() {
                for failure in failures {
                    session.borrow_mut().push_console_entry(
                        acacia_editor::state::ConsoleEntry::error(
                            failure,
                            "Rust editor extensions",
                        ),
                    );
                }
            }
            disabled.extend(commands);
        }
        Ok(disabled)
    }

    fn run_build_processors(&self, stage: &BuildStage) -> Result<Vec<String>, String> {
        self.collect(
            || {
                #[cfg(all(
                    feature = "editor-package-acacia-rendering",
                    feature = "editor-package-acacia-ui"
                ))]
                {
                    crate::editor_events::ManagedEditorCode.run_build_processors(stage)
                }
                #[cfg(not(all(
                    feature = "editor-package-acacia-rendering",
                    feature = "editor-package-acacia-ui"
                )))]
                Ok(Vec::new())
            },
            "buildProcessors",
            serde_json::from_str(&stage.to_json()).map_err(|error| error.to_string())?,
            matches!(stage, BuildStage::Preprocess(_)),
        )
    }

    fn run_asset_postprocessors(
        &self,
        changes: &ImportedAssetChanges,
    ) -> Result<Vec<String>, String> {
        self.collect(
            || {
                #[cfg(all(
                    feature = "editor-package-acacia-rendering",
                    feature = "editor-package-acacia-ui"
                ))]
                {
                    crate::editor_events::ManagedEditorCode.run_asset_postprocessors(changes)
                }
                #[cfg(not(all(
                    feature = "editor-package-acacia-rendering",
                    feature = "editor-package-acacia-ui"
                )))]
                Ok(Vec::new())
            },
            "assetPostprocessors",
            crate::editor_events::asset_changes_json(changes),
            false,
        )
    }
}

#[cfg(test)]
#[path = "../tests/editor_services/rust_extensions.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/editor_services/linked_extensions.rs"]
mod linked_tests;
