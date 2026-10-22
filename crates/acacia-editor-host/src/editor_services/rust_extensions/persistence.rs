use super::*;
use crate::managed_editor::{
    read_rust_window_state, write_rust_window_state, EditorWindowStateLocation,
};

#[derive(Default)]
pub(in crate::editor_services) struct RustWindowStorage {
    project: Option<std::path::PathBuf>,
    location: Option<EditorWindowStateLocation>,
}

impl EditorServices {
    pub(super) fn restore_rust_window_state(
        &self,
        reload: Value,
        saved: Option<crate::managed_editor::WindowStateRead>,
    ) -> Value {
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
        *self.rust_window_storage.borrow_mut() = RustWindowStorage {
            project,
            location: location.clone(),
        };
        if same_project && !reload.is_null() {
            return reload;
        }
        let Some(location) = location else {
            return Value::Null;
        };
        match saved.unwrap_or_else(|| read_rust_window_state(&location)) {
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

    pub(super) fn persist_rust_window_state(&self, capture: &Value) {
        let location = self.rust_window_storage.borrow().location.clone();
        if let Some(location) = location {
            if let Err(error) = write_rust_window_state(&location, capture) {
                self.report_window_storage("saved", error);
            }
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
