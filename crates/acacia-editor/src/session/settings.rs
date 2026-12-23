use super::{EditorCommandResult, EditorRefreshHint, EditorSession, project};
use crate::settings_fields::SettingsPage;

impl EditorSession {
    /// Install the settings pages the loaded plugins declare. The settings
    /// target lists each under its path, after the settings categories.
    pub fn set_settings_pages(&mut self, pages: Vec<SettingsPage>) {
        self.workspace.state.set_settings_pages(pages);
    }

    /// The settings page the Project Settings view shows: the one the user
    /// opened, while the Inspector shows the settings and the settings search
    /// keeps the page.
    pub fn shown_settings_page(&self) -> Option<&str> {
        let state = &self.workspace.state;
        let page = state.settings_page().filter(|_| state.project_settings_target())?;
        let search = self.presentation.inspector.settings_search.trim();
        (search.is_empty() || page.matches(search)).then_some(page.path.as_str())
    }

    /// The value of project-settings field `field_key`, `<category>/<field>`,
    /// as its Inspector row shows it; `None` when no field has that key.
    pub fn project_setting(&self, field_key: &str) -> Option<String> {
        self.workspace.state.project_setting(field_key)
    }

    /// Set the current user's editor directories. User-scope settings are
    /// stored under them, outside the project; without them a user setting
    /// cannot be saved.
    pub fn set_user_paths(&mut self, paths: Option<acacia_paths::AcaciaPaths>) {
        self.workspace.state.set_user_paths(paths);
        self.load_game_view_settings();
        self.load_play_plan_choice();
        self.publish_snapshot();
    }

    /// The file `name` among what the editor keeps for the open project
    /// outside it. There is none without a project or without the user's
    /// directories.
    pub(super) fn project_state_file(&self, name: &str) -> Option<std::path::PathBuf> {
        if self.project_path().is_empty() {
            return None;
        }
        let paths = self.workspace.state.user_paths()?;
        let project = std::path::Path::new(self.project_path());
        Some(paths.scene_view_file(project).with_file_name(name))
    }

    /// Edit one project-settings field, identified by the qualified `field_key`
    /// (`<category>/<field>`, optionally suffixed `[i]` for an indexed CSV slot)
    /// the inspector row reports. The value is validated and clamped against the
    /// category's schema, the category's settings file (user settings live
    /// outside the project) is rewritten in place (preserving unrelated keys),
    /// and the edit is journaled so undo restores the prior bytes (or deletes a
    /// file the edit created).
    pub fn set_project_setting(&mut self, field_key: &str, value: &str) -> EditorCommandResult {
        let edit = project::set_project_setting_journaled(&mut self.workspace.state, field_key, value);
        self.record_setting_edit(edit, field_key, format!("Setting {field_key} already has that value."))
    }

    /// Insert, remove or move an element of the settings list at the
    /// qualified `field_key` (`<category>/<path>`), journaled like a field
    /// edit.
    pub fn edit_project_setting_list(
        &mut self,
        field_key: &str,
        op: crate::state::ComponentArrayOp,
    ) -> EditorCommandResult {
        let edit = project::edit_project_setting_list_journaled(&mut self.workspace.state, field_key, op);
        self.record_setting_edit(edit, field_key, format!("Setting {field_key} did not change."))
    }

    /// The revision of the settings file of category `category_key`, to pass to
    /// [`Self::edit_project_settings`].
    pub fn project_settings_revision(
        &self,
        category_key: &str,
    ) -> Result<acacia_asset::Sha256Digest, project::EditorProjectError> {
        project::project_settings_revision(&self.workspace.state, category_key)
    }

    /// Apply `edits` to the settings of `category_key` as one undo step labelled
    /// `label`. With `expected`, they are refused unless the file still holds
    /// that revision.
    pub fn edit_project_settings(
        &mut self,
        category_key: &str,
        expected: Option<&acacia_asset::Sha256Digest>,
        label: &str,
        edits: &[project::DataFieldEdit<'_>],
    ) -> EditorCommandResult {
        let edit =
            project::edit_project_settings_journaled(&mut self.workspace.state, category_key, expected, label, edits);
        self.record_setting_edit(edit, category_key, format!("Settings {category_key} did not change."))
    }

    /// Journal a settings edit of `key`, a qualified field key or a category
    /// key, for undo/redo, or report why it failed.
    fn record_setting_edit(
        &mut self,
        edit: Result<project::SettingsFileRewrite, project::EditorProjectError>,
        key: &str,
        unchanged: String,
    ) -> EditorCommandResult {
        let operation = match edit {
            Ok(operation) => operation,
            Err(err) => return self.report_project_error("Setting edit failed", "settings", err),
        };
        let refresh_hints = vec![
            EditorRefreshHint::Inspector,
            EditorRefreshHint::Console,
            EditorRefreshHint::History,
        ];
        if !operation.has_effect() {
            return EditorCommandResult::no_op(unchanged, "settings", refresh_hints);
        }
        self.workspace.record_settings_operation(operation);
        let category_key = key.split_once('/').map_or(key, |(category, _)| category);
        let user_preference = self
            .workspace
            .state
            .settings_categories()
            .iter()
            .any(|category| category.key == category_key && category.scope == acacia_app::SettingsScope::User);
        if self.play_session_state().is_active() && !user_preference {
            self.push_console_entry(crate::state::ConsoleEntry::info(
                "Settings change applies on next play.",
                "settings",
            ));
        }
        EditorCommandResult::succeeded(format!("Edited setting {key}."), "settings", refresh_hints)
    }
}
