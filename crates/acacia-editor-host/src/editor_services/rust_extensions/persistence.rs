use super::*;
use crate::managed_editor::{EditorWindowStateLocation, read_rust_window_state, write_rust_window_state};

#[derive(Default)]
pub(in crate::editor_services) struct RustWindowStorage {
    project: Option<std::path::PathBuf>,
    location: Option<EditorWindowStateLocation>,
}

impl EditorServices {
    /// Whether the currently open project matches the project the Rust window
    /// storage last pointed at.
    pub(super) fn is_same_rust_project(&self) -> bool {
        self.rust_window_storage.borrow().project == self.project_root()
    }

    /// Point the Rust window storage at the open project. Returns whether it
    /// is the project the storage already pointed at, whose windows a reload
    /// carries over in memory.
    pub(super) fn refresh_rust_window_storage(&self) -> bool {
        let project = self.project_root();
        let location = project
            .as_ref()
            .and_then(|project| {
                self.dock
                    .borrow()
                    .user_paths()
                    .map(|paths| EditorWindowStateLocation::for_project(paths, project))
            })
            .transpose();
        let location = match location {
            Ok(location) => location,
            Err(error) => {
                self.report_window_storage("loaded", error.to_string());
                None
            }
        };
        let same_project = self.rust_window_storage.borrow().project == project;
        *self.rust_window_storage.borrow_mut() = RustWindowStorage { project, location };
        same_project
    }

    /// The window state `provider` starts with: what a reload of the same
    /// project captured, else what the project saved.
    pub(super) fn restore_rust_window_state(
        &self,
        provider: ExtensionProvider,
        same_project: bool,
        reload: Value,
        saved: Option<crate::managed_editor::WindowStateRead>,
    ) -> Value {
        if same_project && !reload.is_null() {
            return reload;
        }
        let location = self.rust_window_storage.borrow().location.clone();
        let Some(location) = location else {
            return Value::Null;
        };
        match saved.unwrap_or_else(|| read_rust_window_state(&location, provider.state_name())) {
            Ok((state, failures)) => {
                for failure in failures {
                    self.report_window_storage("loaded", failure);
                }
                state
            }
            Err(error) => {
                self.report_window_storage("loaded", error);
                Value::Null
            }
        }
    }

    pub(super) fn persist_rust_window_state(&self, provider: ExtensionProvider, capture: &Value) {
        let location = self.rust_window_storage.borrow().location.clone();
        if let Some(location) = location
            && let Err(error) = write_rust_window_state(&location, provider.state_name(), capture)
        {
            self.report_window_storage("saved", error);
        }
    }

    fn report_window_storage(&self, action: &str, error: String) {
        self.session
            .borrow_mut()
            .push_console_entry(acacia_editor::state::ConsoleEntry::warn(
                format!("Acacia editor window state could not be {action}: {error}"),
                "Rust editor windows",
            ));
    }
}
