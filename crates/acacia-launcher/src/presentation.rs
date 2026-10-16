use crate::*;
use std::path::{Path, PathBuf};

mod wizard;
pub use wizard::{PackageChoiceRow, ProjectWizard};

pub struct LauncherController {
    store: LauncherStore,
    config: LauncherConfig,
    editor_manifest: Option<EditorPackageBuildManifest>,
    projects: Vec<ProjectInfo>,
    selected: Option<PathBuf>,
    pending_removal: Option<ProjectInfo>,
    wizard: ProjectWizard,
}

pub enum ProjectRemoval {
    Unregister,
    Trash,
}
pub enum ProjectOpen {
    AlreadyOpen(u32),
    Opening,
}

impl LauncherController {
    pub fn new(
        store: LauncherStore,
        config: LauncherConfig,
        editor_manifest: Option<EditorPackageBuildManifest>,
    ) -> Self {
        Self {
            store,
            config,
            editor_manifest,
            projects: Vec::new(),
            selected: None,
            pending_removal: None,
            wizard: ProjectWizard::default(),
        }
    }
    pub fn project_root(&self) -> &Path {
        &self.config.project_root
    }
    pub fn graphics_backend(&self) -> GraphicsBackend {
        self.config.graphics_backend
    }
    pub fn projects(&self) -> &[ProjectInfo] {
        &self.projects
    }
    pub fn wizard(&self) -> &ProjectWizard {
        &self.wizard
    }
    pub fn selected_index(&self) -> i32 {
        self.projects
            .iter()
            .position(|project| Some(&project.path) == self.selected.as_ref())
            .map_or(-1, |index| index as i32)
    }
    pub fn selection(&self) -> Option<&ProjectInfo> {
        self.projects.get(self.selected_index() as usize)
    }
    pub fn pending_removal(&self) -> Option<&ProjectInfo> {
        self.pending_removal.as_ref()
    }
    pub fn select(&mut self, index: i32) {
        let path = self
            .projects
            .get(index as usize)
            .map(|project| project.path.clone());
        if path != self.selected {
            self.pending_removal = None;
        }
        self.selected = path;
    }
    pub fn refresh(&mut self) {
        // A refresh also forgets the editors that have exited since the last
        // one. A failed save keeps their sessions on disk until a later save,
        // and every reader checks the pid before trusting a session anyway.
        if crate::lifecycle::clean_inactive_sessions(&mut self.config) {
            let _ = self.store.save_config(&self.config);
        }
        self.projects =
            scan_projects_with_editor_manifest(&self.config, self.editor_manifest.as_ref());
        if self.selection().is_none() {
            self.selected = None;
            self.pending_removal = None;
        }
    }
    pub fn change_project_root(&mut self, path: PathBuf) -> Result<(), LauncherError> {
        set_project_root(&self.store, &mut self.config, path)?;
        self.refresh();
        Ok(())
    }
    pub fn change_graphics_backend(
        &mut self,
        backend: GraphicsBackend,
    ) -> Result<(), LauncherError> {
        self.config.graphics_backend = backend;
        self.store.save_config(&self.config)
    }
    pub fn register(&mut self, path: PathBuf) -> Result<ProjectInfo, LauncherError> {
        let project = register_project(&self.store, &mut self.config, path)?;
        self.refresh();
        Ok(project)
    }
    pub fn request_removal(&mut self, index: i32) {
        self.select(index);
        self.pending_removal = self.selection().cloned();
    }
    pub fn cancel_removal(&mut self) {
        self.pending_removal = None;
    }
    pub fn remove_pending<T: Trash>(
        &mut self,
        action: ProjectRemoval,
        trash: &T,
    ) -> Result<(), LauncherError> {
        let project = self
            .pending_removal
            .as_ref()
            .ok_or(LauncherError::NoPendingProjectRemoval)?;
        match action {
            ProjectRemoval::Unregister
                if removable_from_list(project.external, project.missing) =>
            {
                unregister_project(&self.store, &mut self.config, &project.path)?
            }
            ProjectRemoval::Trash if movable_to_trash(project.missing) => {
                delete_project(&self.store, &mut self.config, &project.path, trash)?
            }
            _ => return Err(LauncherError::ProjectRemovalUnavailable),
        }
        self.pending_removal = None;
        self.selected = None;
        self.refresh();
        Ok(())
    }
    pub fn reveal(&self, index: i32) -> Result<(), LauncherError> {
        let project = self
            .projects
            .get(index as usize)
            .ok_or(LauncherError::NoProjectSelected)?;
        reveal_project(&project.path)
    }
    pub fn open(
        &mut self,
        index: i32,
        startup: impl FnOnce(EditorStartup) + Send + 'static,
    ) -> Result<ProjectOpen, LauncherError> {
        let path = self
            .projects
            .get(index as usize)
            .ok_or(LauncherError::NoProjectSelected)?
            .path
            .clone();
        if let Some(pid) = active_session_pid(&mut self.config, &path) {
            return Ok(ProjectOpen::AlreadyOpen(pid));
        }
        let mut launch = launch_project(&self.store, &mut self.config, &path)?;
        std::thread::spawn(move || {
            let result = launch.wait_for_startup();
            startup(result);
            let _ = launch.child.wait();
        });
        self.refresh();
        Ok(ProjectOpen::Opening)
    }
}

/// Whether the delete banner should offer "Remove from List" for a project
/// with these flags. Removing from the list drops the launcher's known/recent
/// entry without touching disk, so it is offered when the folder is `missing`
/// (gone from disk -- it can never be moved to Trash, and would otherwise be
/// stuck in the list forever) or when the project is `external` (registered
/// from outside the launcher's project root, where removing the entry and
/// deleting the folder are two distinct user intents).
pub fn removable_from_list(external: bool, missing: bool) -> bool {
    external || missing
}

/// Whether the delete banner should offer "Move to Trash": only while the
/// folder still exists on disk, since there is nothing to trash for a missing
/// folder.
pub fn movable_to_trash(missing: bool) -> bool {
    !missing
}

/// The status-line confirmation prompt for the delete banner, matching which
/// actions the banner actually offers for the selected project.
pub fn delete_prompt(can_remove: bool, can_trash: bool) -> &'static str {
    match (can_remove, can_trash) {
        (true, true) => "Confirm removing project from the list or moving it to Trash",
        (true, false) => "Confirm removing project from the list",
        (false, true) => "Confirm moving project to Trash",
        // A project is always either present (Trash) or missing (Remove from
        // List), so the banner is never shown with neither action available.
        (false, false) => "Confirm removing project",
    }
}

pub fn empty_projects_message(project_root: &Path) -> String {
    if project_root.exists() {
        format!(
            "No projects found in {}. Click New Project to create one.",
            project_root.display()
        )
    } else {
        format!(
            "Project root does not exist: {}. Click New Project to create it.",
            project_root.display()
        )
    }
}

pub fn project_details(project: &ProjectInfo) -> String {
    let packages = if project.engine_packages.is_empty() {
        "No engine slices".to_string()
    } else {
        project.engine_packages.join(", ")
    };
    let targets = if project.platform_targets.is_empty() {
        "No platform target package enabled".to_string()
    } else {
        project.platform_targets.join(", ")
    };
    format!("{packages}\nTargets: {targets}")
}

#[cfg(test)]
#[path = "tests/presentation/mod.rs"]
mod tests;
