use super::{project, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::settings_fields::SettingsPage;

impl EditorSession {
    /// Install the settings pages the loaded plugins declare. The settings
    /// target lists each under its path, after the settings categories.
    pub fn set_settings_pages(&mut self, pages: Vec<SettingsPage>) {
        self.workspace.state.set_settings_pages(pages);
    }

    /// Set the current user's editor directories. User-scope settings are
    /// stored under them, outside the project; without them a user setting
    /// cannot be saved.
    pub fn set_user_paths(&mut self, paths: Option<acacia_paths::AcaciaPaths>) {
        self.workspace.state.set_user_paths(paths);
    }

    /// Edit one project-settings field, identified by the qualified `field_key`
    /// (`<category>/<field>`, optionally suffixed `[i]` for an indexed CSV slot)
    /// the inspector row reports. The value is validated and clamped against the
    /// category's schema, the category's settings file (user settings live
    /// outside the project) is rewritten in place (preserving unrelated keys),
    /// and the edit is journaled so undo restores the prior bytes (or deletes a
    /// file the edit created).
    pub fn set_project_setting(&mut self, field_key: &str, value: &str) -> EditorCommandResult {
        match project::set_project_setting_journaled(&mut self.workspace.state, field_key, value) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_settings_operation(operation);
                    if self.play_session_state().is_active() {
                        self.push_console_entry(crate::state::ConsoleEntry::info(
                            "Settings change applies on next play.",
                            "settings",
                        ));
                    }
                    EditorCommandResult::succeeded(
                        format!("Edited setting {field_key}."),
                        "settings",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("Setting {field_key} already has that value."),
                        "settings",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("Setting edit failed", "settings", err),
        }
    }
}
