use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

use serde_json::Value;

pub(super) mod persistence;

use super::EditorServices;
use crate::{
    builds::BuildStage,
    editor_events::{EditorCode, EditorEvent, PlayModeHook},
    import_watcher::ImportedAssetChanges,
    managed_editor::ManagedEditorDeclarations,
};

impl EditorServices {
    pub(crate) fn call_rust_editor(
        &self,
        operation: &str,
        arguments: Value,
    ) -> Result<Value, String> {
        let image = self
            .rust_editor
            .borrow()
            .clone()
            .ok_or("No Rust editor image is loaded")?;
        image.call(operation, arguments, None)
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

    pub(super) fn replace_rust_editor(
        &self,
        image: Option<Rc<acacia_editor_rs::LoadedEditorImage>>,
        saved: Option<crate::managed_editor::WindowStateRead>,
    ) {
        self.shutdown_rust_editor();
        let reload = self.rust_window_reload.borrow_mut().take();
        let state = self.restore_rust_window_state(reload, saved);
        if let Some(image) = image {
            *self.rust_editor.borrow_mut() = Some(Rc::clone(&image));
            // SAFETY: The process owns this callback for the entire editor
            // lifetime; it validates buffers and catches panics at the boundary.
            let host = unsafe {
                acacia_editor_rs::EditorHostCallback::new(
                    crate::managed_editor::live_host::rust_dispatch,
                )
            };
            let result = image.call("initialize", state, Some(host));
            self.report_rust_result(result);
        }
    }

    pub(super) fn shutdown_rust_editor(&self) {
        let old = self.rust_editor.borrow().clone();
        if let Some(old) = old {
            if self.rust_window_reload.borrow().is_null() {
                match old.call("windowCapture", Value::Null, None) {
                    Ok(state) => {
                        self.report_rust_result(Ok(state["failures"].clone()));
                        self.persist_rust_window_state(&state);
                    }
                    Err(error) => self.report_rust_result(Err(error)),
                }
            }
            self.report_rust_result(old.call("shutdown", Value::Null, None));
        }
        self.rust_editor.borrow_mut().take();
    }

    pub(super) fn retire_rust_editor_for_reload(
        &self,
    ) -> Result<(), crate::managed_editor::ManagedEditorLoadError> {
        let old = self.rust_editor.borrow().clone();
        if let Some(old) = old {
            let state = old
                .call("windowCapture", Value::Null, None)
                .map_err(crate::managed_editor::ManagedEditorLoadError::Project)?;
            self.report_rust_result(Ok(state["failures"].clone()));
            self.persist_rust_window_state(&state);
            *self.rust_window_reload.borrow_mut() = state;
            self.editor_events.disconnect();
            self.render.set_extension_gizmos(None);
            self.shutdown_rust_editor();
        }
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
            rust: self.rust_editor.borrow().clone(),
            session: Rc::downgrade(&self.session),
        };
        if code.coreclr || code.rust.is_some() {
            self.editor_events
                .connect(Rc::new(code), &self.session.borrow());
        } else {
            self.editor_events.disconnect();
        }
    }
}

struct ExtensionEditorCode {
    coreclr: bool,
    rust: Option<Rc<acacia_editor_rs::LoadedEditorImage>>,
    session: Weak<RefCell<acacia_editor::session::EditorSession>>,
}

fn strings(value: Result<Value, String>) -> Result<Vec<String>, String> {
    serde_json::from_value(value?).map_err(|error| error.to_string())
}

impl ExtensionEditorCode {
    fn rust(&self, operation: &str, arguments: Value) -> Result<Vec<String>, String> {
        self.rust.as_ref().map_or_else(
            || Ok(Vec::new()),
            |image| strings(image.call(operation, arguments, None)),
        )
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
        values.extend(
            self.rust(operation, arguments)
                .unwrap_or_else(|error| vec![error]),
        );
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
        if let Some(image) = &self.rust {
            let state = image.call("disabledCommands", Value::Null, None)?;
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
