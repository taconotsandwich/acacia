use std::path::Path;

use acacia_api_desc::DescriptorManifest;

use super::{project, EditorProjectError, EditorService};
use crate::{
    project::LoadedProjectInfo,
    state::{EditorPanelSnapshot, EditorState},
};

impl EditorService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_state(state: EditorState) -> Self {
        Self {
            state,
            ..Self::default()
        }
    }

    /// Install the project-settings schemas the inspector renders when the
    /// project-settings target is active, one per registered settings provider.
    /// editor-core stays decoupled from the provider crates: the *shell* builds
    /// this list from the engine's `SettingsRegistry` (each
    /// [`SettingsCategory`](crate::settings_fields::SettingsCategory) carries the
    /// file stem `key`, the display `label`, and the provider's
    /// [`SettingsSchema`](acacia_app::SettingsSchema)) and supplies it here at
    /// construction. The list is empty by default, so an editor-core test or a
    /// shell that registers no providers simply renders no settings sections.
    ///
    /// Builder form for the common construct-then-configure path; see
    /// [`Self::set_settings_categories`] for the in-place setter.
    pub fn with_settings_categories(
        mut self,
        categories: Vec<crate::settings_fields::SettingsCategory>,
    ) -> Self {
        self.state.set_settings_categories(categories);
        self
    }

    /// Replace the injected project-settings schemas in place. See
    /// [`Self::with_settings_categories`] for the builder form and the shape of
    /// the list.
    pub fn set_settings_categories(
        &mut self,
        categories: Vec<crate::settings_fields::SettingsCategory>,
    ) {
        self.state.set_settings_categories(categories);
    }

    pub fn open_project(
        path: impl AsRef<Path>,
    ) -> Result<(Self, LoadedProjectInfo), EditorProjectError> {
        let mut state = EditorState::default();
        let project = project::open_project_into_state(&mut state, path)?;
        Ok((Self::from_state(state), project))
    }

    pub fn create_project(
        path: impl AsRef<Path>,
        template: project::ProjectTemplate,
    ) -> Result<(Self, LoadedProjectInfo), EditorProjectError> {
        let mut state = EditorState::default();
        let project = project::create_project_into_state(&mut state, path, template)?;
        Ok((Self::from_state(state), project))
    }

    pub fn snapshot(&self) -> EditorPanelSnapshot {
        let mut snapshot = self.state.snapshot();
        // The state snapshot defaults `jobs` empty; the service owns the queue, so
        // override it here. The shell's Jobs refresh hint reads this to feed the
        // Tasks panel without poking the private job list directly.
        snapshot.jobs = self.jobs.clone();
        snapshot.script_reload_state = self.script_reload_state;
        snapshot.script_change_policy = self.script_change_policy;
        // The Timeline and Animation panels bind against different selected
        // `.acaciadata` types. Parse them here (the service can reach project
        // source files) so the panel sinks read strict context data straight off
        // the snapshot.
        #[cfg(feature = "editor-package-acacia-timeline")]
        {
            snapshot.timeline_panel = project::selected_timeline_view(&self.state);
        }
        #[cfg(feature = "editor-package-acacia-animation")]
        {
            snapshot.animation_panel = project::selected_animation_view(&self.state);
        }
        snapshot
    }

    pub fn component_manifest(&self) -> Option<&DescriptorManifest> {
        self.state.component_manifest()
    }

    /// Absolute path of the open project, or `""` when none is open.
    pub fn project_path(&self) -> &str {
        self.state.project_path()
    }

    /// Whether a world document is currently loaded (and therefore playable).
    pub fn has_world(&self) -> bool {
        self.state.world_document_path().is_some()
    }

    pub fn world_document_id(&self) -> Option<&str> {
        self.state.world_document_path()
    }

    pub fn world_document_path(&self) -> Option<&str> {
        self.state.world_document_path()
    }

    pub fn world_document_name(&self) -> Option<&str> {
        self.state.world_document_name()
    }

    /// Resolve the nearest frameable node for a Frame-Selected request on `id`.
    /// Delegates to [`EditorState::frameable_node_id`]: a dimensional node frames
    /// itself; a general node resolves to its nearest dimensional ancestor, or
    /// `None` when there is none (the viewport then no-ops with a status).
    pub fn frameable_node_id(&self, id: &str) -> Option<String> {
        self.state.frameable_node_id(id)
    }

    /// Serialize the current authoring world (including unsaved edits) to a
    /// [`NodeFile`] so a play backend can load the live state, not just what is
    /// on disk.
    pub fn to_node_file(&self) -> Result<acacia_node::NodeFile, crate::state::EditorStateError> {
        self.state.to_node_file()
    }

    /// Append a console entry (e.g. a forwarded play-session log line).
    pub fn push_console_entry(&mut self, entry: crate::state::ConsoleEntry) {
        self.state.push_console_entry(entry);
    }
}
