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
    editor_events::{EditorCode, EditorEvent, ManagedProviderCode, PlayModeHook},
    import_watcher::ImportedAssetChanges,
    managed_editor::{ExtensionProvider, RustEditor},
};

impl EditorServices {
    /// The running Rust code behind `provider`.
    pub(crate) fn rust_editor(&self, provider: ExtensionProvider) -> Option<RustEditor> {
        match provider {
            ExtensionProvider::CoreClr | ExtensionProvider::Native => None,
            ExtensionProvider::Linked => self
                .linked_editor
                .as_ref()
                .filter(|linked| linked.is_running())
                .map(|linked| RustEditor::linked(Rc::clone(linked))),
        }
    }

    /// The Rust providers with running code.
    pub(crate) fn rust_providers(&self) -> Vec<ExtensionProvider> {
        self.rust_editor(ExtensionProvider::Linked)
            .map(|editor| editor.provider())
            .into_iter()
            .collect()
    }

    pub(super) fn call_rust_editor_typed(
        &self,
        provider: ExtensionProvider,
        operation: &str,
        arguments: Value,
    ) -> Result<Value, crate::managed_editor::RustEditorCallError> {
        let editor = self
            .rust_editor(provider)
            .ok_or(crate::managed_editor::RustEditorCallError::LinkedSessionNotRunning)?;
        editor.call(operation, arguments)
    }

    pub(crate) fn call_rust_editor(
        &self,
        provider: ExtensionProvider,
        operation: &str,
        arguments: Value,
    ) -> Result<Value, String> {
        self.call_rust_editor_typed(provider, operation, arguments)
            .map_err(|error| error.to_string())
    }

    /// What the package editors the open project runs declare, for the next
    /// extension load. An editor that links no package editors runs none.
    pub(super) fn linked_declarations(
        &self,
    ) -> Result<crate::managed_editor::LinkedDeclarations, crate::managed_editor::ManagedEditorLoadError> {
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
    pub(super) fn project_linked_plugins(&self, linked: &dyn acacia_editor_rs::LinkedEditors) -> BTreeSet<String> {
        let Some(project) = self.project_root() else {
            return BTreeSet::new();
        };
        let wanted = match crate::project_packages::editor_plugins_for_project(&project) {
            Ok(plugins) => plugins,
            Err(error) => {
                self.report_rust_result(Err(format!("The project's package editors are unavailable: {error}")));
                return BTreeSet::new();
            }
        };
        let (active, missing) = linked_plugins(
            wanted,
            &linked.plugins(),
            acacia_editor_protocol::editor_registry().entries::<acacia_editor_protocol::LinkedPackageEditor>(),
        );
        for plugin in missing {
            self.session
                .borrow_mut()
                .push_console_entry(acacia_editor::state::ConsoleEntry::warn(
                    format!("The package editor '{plugin}' of an enabled package is not part of this editor build."),
                    "Rust editor extensions",
                ));
        }
        active
    }

    /// The Rust code an install of the `linked` plugins runs, before it has
    /// started.
    pub(super) fn installed_rust_editors(&self, linked: &BTreeSet<String>) -> Vec<RustEditor> {
        self.linked_editor
            .as_ref()
            .filter(|_| !linked.is_empty())
            .map(|editors| RustEditor::linked(Rc::clone(editors)))
            .into_iter()
            .collect()
    }

    /// Start the `linked` package editors with the windows they last had.
    pub(super) fn replace_rust_editor(
        &self,
        linked: &BTreeSet<String>,
        saved: Option<crate::managed_editor::WindowStateRead>,
    ) {
        let project = self.project_root();
        let project_key = project.as_deref().map(acacia_paths::project_path_key);
        let same_project = self.is_same_rust_project();
        let unload_reason = if same_project {
            acacia_editor_rs::CodeUnloadReason::Reload
        } else {
            acacia_editor_rs::CodeUnloadReason::Shutdown
        };
        self.shutdown_rust_editor_with(unload_reason);
        if !same_project {
            *self.rust_loaded_project.borrow_mut() = None;
        }
        let _ = self.refresh_rust_window_storage();
        let mut reload = std::mem::take(&mut *self.rust_window_reload.borrow_mut());
        if let Some(editors) = self.linked_editor.as_ref().filter(|_| !linked.is_empty()) {
            let load_reason = match (&*self.rust_loaded_project.borrow(), &project_key) {
                (Some(loaded), Some(current)) if loaded == current => acacia_editor_rs::CodeLoadReason::Reload,
                _ => acacia_editor_rs::CodeLoadReason::Initial,
            };
            let state = self.restore_rust_window_state(
                ExtensionProvider::Linked,
                same_project,
                reload.remove(&ExtensionProvider::Linked).unwrap_or_default(),
                saved,
            );
            // Set first: the windows it restores load their documents while
            // it starts.
            self.linked_plugins.borrow_mut().clone_from(linked);
            let result = editors
                .initialize(
                    linked,
                    project.as_deref(),
                    &state,
                    load_reason,
                    Box::new(crate::managed_editor::live_host::linked_dispatch),
                )
                .map_err(|error| error.to_string());
            if editors.is_running() {
                if let Some(key) = project_key {
                    *self.rust_loaded_project.borrow_mut() = Some(key);
                }
            } else {
                self.linked_plugins.borrow_mut().clear();
            }
            self.report_rust_result(result);
        } else if project_key.is_some() && *self.rust_loaded_project.borrow() != project_key {
            *self.rust_loaded_project.borrow_mut() = None;
        }
    }

    /// Stop the package editors for shutdown or project close, clearing the
    /// loaded-project tracker so the next project starts with `Initial`.
    pub(super) fn shutdown_rust_editor(&self) {
        self.shutdown_rust_editor_with(acacia_editor_rs::CodeUnloadReason::Shutdown);
        *self.rust_loaded_project.borrow_mut() = None;
    }

    /// Stop the package editors with `reason`, saving the windows a reload has
    /// not captured already.
    pub(super) fn shutdown_rust_editor_with(&self, reason: acacia_editor_rs::CodeUnloadReason) {
        for provider in self.rust_providers() {
            let Some(editor) = self.rust_editor(provider) else {
                continue;
            };
            if !self.rust_window_reload.borrow().contains_key(&provider) {
                match editor.call("windowCapture", Value::Null) {
                    Ok(state) => {
                        self.report_rust_result(Ok(state["failures"].clone()));
                        self.persist_rust_window_state(provider, &state);
                    }
                    Err(error) => self.report_rust_result(Err(error.to_string())),
                }
            }
            self.report_rust_result(Ok(editor.shutdown(reason)));
        }
        self.linked_plugins.borrow_mut().clear();
        if let Ok(mut session) = self.session.try_borrow_mut() {
            for hooks in
                acacia_editor_protocol::editor_registry().entries::<crate::extension_hooks::EditorExtensionHooks>()
            {
                (hooks.reset)(&mut session);
            }
        }
    }

    pub(super) fn retire_rust_editor_for_reload(&self) -> Result<(), crate::managed_editor::ManagedEditorLoadError> {
        let providers = self.rust_providers();
        if providers.is_empty() {
            return Ok(());
        }
        let same_project = self.is_same_rust_project();
        for provider in providers {
            let state = self.call_rust_editor_typed(provider, "windowCapture", Value::Null)?;
            self.report_rust_result(Ok(state["failures"].clone()));
            self.persist_rust_window_state(provider, &state);
            self.rust_window_reload.borrow_mut().insert(provider, state);
        }
        self.editor_events.disconnect();
        self.render.set_extension_gizmos(None);
        let unload_reason = if same_project {
            acacia_editor_rs::CodeUnloadReason::Reload
        } else {
            acacia_editor_rs::CodeUnloadReason::Shutdown
        };
        self.shutdown_rust_editor_with(unload_reason);
        if !same_project {
            self.rust_window_reload.borrow_mut().clear();
            *self.rust_loaded_project.borrow_mut() = None;
        }
        Ok(())
    }

    pub(super) fn report_rust_result(&self, result: Result<Value, String>) {
        let failures = result
            .and_then(|value| serde_json::from_value::<Vec<String>>(value).map_err(|error| error.to_string()))
            .unwrap_or_else(|error| vec![error]);
        for failure in failures {
            self.session
                .borrow_mut()
                .push_console_entry(acacia_editor::state::ConsoleEntry::error(
                    failure,
                    "Rust editor extensions",
                ));
        }
    }

    pub(super) fn connect_extension_events(&self) {
        let invocations = self.extension_invocations.borrow().clone();
        let code = ExtensionEditorCode {
            managed: invocations
                .uses_coreclr()
                .then(|| Rc::new(crate::editor_events::ManagedEditorCode) as Rc<dyn ManagedProviderCode>),
            rust: self
                .rust_providers()
                .into_iter()
                .filter_map(|provider| self.rust_editor(provider))
                .collect(),
            invocations,
            native: self.native_plugins.borrow().callbacks(),
            session: Rc::downgrade(&self.session),
        };
        if code.managed.is_some() || !code.rust.is_empty() || code.native.has_subscriptions() {
            self.editor_events.connect(Rc::new(code), &self.session.borrow());
            self.sync_profiler_subscription();
        } else {
            self.editor_events.disconnect();
        }
    }
}

struct ExtensionEditorCode {
    /// The managed session's code, when the session runs C# editor code.
    managed: Option<Rc<dyn ManagedProviderCode>>,
    /// The running Rust code of the package editors.
    rust: Vec<RustEditor>,
    /// The provider of each command, for the commands of a provider whose
    /// validators cannot be read.
    invocations: crate::managed_editor::ExtensionInvocations,
    native: super::native_plugins::PluginCallbacks,
    session: Weak<RefCell<acacia_editor::session::EditorSession>>,
}

/// Split the `wanted` plugins into those the linked SDK session runs and those
/// absent from both the SDK session and the registered `LinkedPackageEditor`
/// entries.
fn linked_plugins(
    wanted: BTreeSet<String>,
    linked: &BTreeSet<&str>,
    registered: &[acacia_editor_protocol::LinkedPackageEditor],
) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut active = BTreeSet::new();
    let mut missing = BTreeSet::new();
    for plugin in wanted {
        if linked.contains(plugin.as_str()) {
            active.insert(plugin);
        } else if !registered.iter().any(|entry| entry.plugin == plugin) {
            missing.insert(plugin);
        }
    }
    (active, missing)
}

fn strings(
    value: Result<Value, crate::managed_editor::RustEditorCallError>,
) -> Result<Vec<String>, crate::editor_events::EditorCodeError> {
    Ok(serde_json::from_value(value?)?)
}

/// The commands a Rust editor's validators disable, and the validators
/// that failed.
pub(super) fn validators(
    editor: &RustEditor,
) -> Result<(Vec<String>, Vec<String>), crate::editor_events::EditorCodeError> {
    let state = editor.call("disabledCommands", Value::Null)?;
    Ok((
        strings(Ok(state["disabled"].clone()))?,
        strings(Ok(state["failures"].clone()))?,
    ))
}

impl ExtensionEditorCode {
    /// Disable every command of `provider`, whose validators could not be
    /// read, and the Console entry that says why.
    fn unreadable(
        &self,
        provider: ExtensionProvider,
        error: &crate::editor_events::EditorCodeError,
        disabled: &mut Vec<String>,
    ) -> acacia_editor::state::ConsoleEntry {
        disabled.extend(self.invocations.commands_of(provider).map(str::to_owned));
        let source = if provider == ExtensionProvider::CoreClr {
            "editor extensions"
        } else {
            "Rust editor extensions"
        };
        acacia_editor::state::ConsoleEntry::error(
            format!("Editor menu validators could not be read, so their commands are disabled: {error}"),
            source,
        )
    }
}

impl EditorCode for ExtensionEditorCode {
    fn run_hooks(&self, hook: PlayModeHook) -> Result<(), crate::editor_events::EditorCodeError> {
        let mut failures = Vec::new();
        for provider in ExtensionProvider::CODE_START_ORDER {
            match provider {
                ExtensionProvider::CoreClr => {
                    if let Some(code) = &self.managed
                        && let Err(error) = code.run_hooks(hook)
                    {
                        failures.push(error.to_string());
                    }
                }
                ExtensionProvider::Linked => {
                    let argument = Value::String(hook.name().to_owned());
                    for editor in &self.rust {
                        failures.extend(
                            strings(editor.call("hooks", argument.clone()))
                                .unwrap_or_else(|error| vec![error.to_string()]),
                        );
                    }
                }
                ExtensionProvider::Native => {}
            }
        }
        Ok(acacia_editor_protocol::join_failures(failures)?)
    }

    fn has_subscribers(&self, kind: acacia_editor_protocol::events::EditorEventKind) -> bool {
        self.native.has_subscribers(kind)
            || self.managed.as_ref().is_some_and(|code| code.has_subscribers(kind))
            || self.rust.iter().any(|editor| editor.has_event_subscribers(kind))
    }

    fn raise(&self, event: &EditorEvent) -> Result<(), crate::editor_events::EditorCodeError> {
        let kind = event.event_kind();
        if self.native.has_subscribers(kind) {
            self.native.raise(event);
        }
        let mut failures = Vec::new();
        for provider in ExtensionProvider::CODE_START_ORDER {
            match provider {
                ExtensionProvider::CoreClr => {
                    if let Some(code) = &self.managed
                        && code.has_subscribers(kind)
                        && let Err(error) = code.raise(event)
                    {
                        failures.push(error.to_string());
                    }
                }
                ExtensionProvider::Linked => {
                    let subscribed_rust: Vec<_> = self
                        .rust
                        .iter()
                        .filter(|editor| editor.has_event_subscribers(kind))
                        .collect();
                    if !subscribed_rust.is_empty() {
                        let arguments: Value = serde_json::from_str(&event.to_json())?;
                        for editor in subscribed_rust {
                            failures.extend(
                                strings(editor.call("event", arguments.clone()))
                                    .unwrap_or_else(|error| vec![error.to_string()]),
                            );
                        }
                    }
                }
                ExtensionProvider::Native => {}
            }
        }
        Ok(acacia_editor_protocol::join_failures(failures)?)
    }

    /// Each provider answers on its own: one whose validators cannot be read
    /// has all of its commands disabled, and the others still answer.
    fn disabled_commands(&self) -> Result<Vec<String>, crate::editor_events::EditorCodeError> {
        let mut disabled = Vec::new();
        let mut failures = Vec::new();
        for provider in ExtensionProvider::CODE_START_ORDER {
            match provider {
                ExtensionProvider::CoreClr => {
                    if let Some(code) = &self.managed {
                        match code.disabled_commands() {
                            Ok(commands) => disabled.extend(commands),
                            Err(error) => {
                                failures.push(self.unreadable(ExtensionProvider::CoreClr, &error, &mut disabled))
                            }
                        }
                    }
                }
                ExtensionProvider::Linked => {
                    for editor in &self.rust {
                        match validators(editor) {
                            Ok((commands, validator_failures)) => {
                                disabled.extend(commands);
                                failures.extend(validator_failures.into_iter().map(|failure| {
                                    acacia_editor::state::ConsoleEntry::error(failure, "Rust editor extensions")
                                }));
                            }
                            Err(error) => failures.push(self.unreadable(editor.provider(), &error, &mut disabled)),
                        }
                    }
                }
                ExtensionProvider::Native => {}
            }
        }
        if let Some(session) = self.session.upgrade()
            && !failures.is_empty()
        {
            let mut session = session.borrow_mut();
            for failure in failures {
                session.push_console_entry(failure);
            }
            session.publish_snapshot();
        }
        Ok(disabled)
    }

    fn run_build_processors(&self, stage: &BuildStage) -> Result<Vec<String>, crate::editor_events::EditorCodeError> {
        let stop_on_failure = matches!(stage, BuildStage::Preprocess(_));
        let base_arguments: Value = serde_json::from_str(&stage.to_json())?;
        let mut failures = Vec::new();
        for processor in self.invocations.ordered_build_processors() {
            let outcome = match processor.provider {
                ExtensionProvider::CoreClr => match &self.managed {
                    Some(code) => code
                        .run_build_processor(stage, &processor.type_name)
                        .unwrap_or_else(|error| vec![error.to_string()]),
                    None => continue,
                },
                ExtensionProvider::Linked => {
                    let Some(editor) = self.rust.iter().find(|editor| editor.provider() == processor.provider) else {
                        continue;
                    };
                    let mut arguments = base_arguments.clone();
                    if let Some(object) = arguments.as_object_mut() {
                        object.insert("processor".to_owned(), Value::String(processor.type_name.clone()));
                    }
                    strings(editor.call("buildProcessors", arguments)).unwrap_or_else(|error| vec![error.to_string()])
                }
                ExtensionProvider::Native => continue,
            };
            failures.extend(outcome);
            if stop_on_failure && !failures.is_empty() {
                break;
            }
        }
        Ok(failures)
    }

    fn run_asset_postprocessors(
        &self,
        changes: &ImportedAssetChanges,
    ) -> Result<Vec<String>, crate::editor_events::EditorCodeError> {
        let changes_json = crate::editor_events::asset_changes_json(changes);
        let mut failures = Vec::new();
        for processor in self.invocations.ordered_asset_postprocessors() {
            let outcome = match processor.provider {
                ExtensionProvider::CoreClr => match &self.managed {
                    Some(code) => code
                        .run_asset_postprocessor(changes, &processor.type_name)
                        .unwrap_or_else(|error| vec![error.to_string()]),
                    None => continue,
                },
                ExtensionProvider::Linked => {
                    let Some(editor) = self.rust.iter().find(|editor| editor.provider() == processor.provider) else {
                        continue;
                    };
                    let arguments = serde_json::json!({
                        "changes": changes_json,
                        "processor": processor.type_name,
                    });
                    strings(editor.call("assetPostprocessors", arguments))
                        .unwrap_or_else(|error| vec![error.to_string()])
                }
                ExtensionProvider::Native => continue,
            };
            failures.extend(outcome);
        }
        Ok(failures)
    }
}

#[cfg(test)]
#[path = "../tests/editor_services/rust_extensions.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/editor_services/linked_extensions.rs"]
pub(crate) mod linked_tests;
