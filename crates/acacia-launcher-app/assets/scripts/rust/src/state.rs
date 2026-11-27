use std::{path::PathBuf, task::Waker};

use acacia_core::{GraphicsBackendPreference, Resource};
use acacia_launcher::LauncherError;
use acacia_launcher::config::graphics_backend_label;
use acacia_launcher::launch::progress::OpeningOutcome;
use acacia_launcher::presentation::{
    EditorNews, LauncherController, ProjectOpen, ProjectRemoval, movable_to_trash, removable_from_list,
};
use acacia_launcher::project::ProjectInfo;
use acacia_launcher::store::SystemTrash;

#[derive(Clone, Copy)]
pub enum FolderTarget {
    Root,
    External,
}

/// The project the delete dialog asks about, what it asks, and which
/// removals it offers.
pub struct DeleteRequest {
    pub path: PathBuf,
    pub name: String,
    pub message: String,
    pub remove: bool,
    pub trash: bool,
}

pub struct LauncherState {
    pub controller: LauncherController,
    pub templates: Vec<(String, String)>,
    pub status: String,
    pub project_root_input: String,
    pub external_path: String,
    pub project_name: String,
    pub create_error: String,
    pub revision: u64,
    pub folder_request: Option<FolderTarget>,
    pub folder_open: bool,
    pub delete_request: Option<DeleteRequest>,
    pub delete_open: bool,
}
impl Resource for LauncherState {}

impl LauncherState {
    pub fn new(mut controller: LauncherController, templates: Vec<(String, String)>) -> Self {
        controller.refresh();
        let project_root_input = controller.project_root().display().to_string();
        Self {
            controller,
            templates,
            project_root_input,
            status: "Ready".into(),
            external_path: String::new(),
            project_name: String::new(),
            create_error: String::new(),
            revision: 1,
            folder_request: None,
            folder_open: false,
            delete_request: None,
            delete_open: false,
        }
    }

    /// Wake `waker` whenever work finishing off the frame, such as an editor
    /// reporting how far it got opening a project, has something new to show.
    pub fn with_waker(mut self, waker: Waker) -> Self {
        self.controller.set_waker(waker);
        self
    }

    pub fn poll(&mut self) {
        for (_, news) in self.controller.take_news() {
            self.status = match news {
                EditorNews::Ended(OpeningOutcome::Ready) => "Opened project in editor".into(),
                EditorNews::Ended(OpeningOutcome::Cancelled) => "Cancelled opening the project".into(),
                EditorNews::Ended(
                    OpeningOutcome::Failed { reason }
                    | OpeningOutcome::NotStarted { reason }
                    | OpeningOutcome::Unfollowable { reason },
                ) => format!("Open failed: {reason}"),
                EditorNews::Ended(OpeningOutcome::Exited { status, .. }) => format!(
                    "Open failed: the editor exited ({})",
                    status.as_deref().unwrap_or("status unknown")
                ),
                EditorNews::Closed { crash: None } => "Editor closed".into(),
                EditorNews::Closed { crash: Some(crash) } => {
                    format!("Editor quit unexpectedly ({crash})")
                }
            };
            self.revision += 1;
        }
    }

    pub fn select(&mut self, key: &str) {
        if let Some(index) = self
            .controller
            .projects()
            .iter()
            .position(|project| project.path.to_string_lossy() == key)
        {
            self.controller.select(index as i32);
            self.present_projects();
            self.revision += 1;
        }
    }

    /// Pick the backend the editor starts on next; `key` is its settings name.
    pub fn choose_graphics_backend(&mut self, key: &str) {
        let Some(backend) = GraphicsBackendPreference::ALL
            .into_iter()
            .find(|backend| backend.name() == key)
        else {
            return;
        };
        if backend == self.controller.graphics_backend() {
            return;
        }
        self.status = match self.controller.change_graphics_backend(backend) {
            Ok(()) => format!("Editor graphics set to {}", graphics_backend_label(backend)),
            Err(error) => format!("Graphics backend failed: {error}"),
        };
        self.revision += 1;
    }

    /// Slint redraws the project list after a selection, a removal prompt and
    /// every rescan, and the redraw puts the project root back in its field.
    fn present_projects(&mut self) {
        self.project_root_input = self.controller.project_root().display().to_string();
    }

    /// Slint's `refresh_window`: rescan the projects, then redraw them.
    fn refresh_window(&mut self) {
        self.controller.refresh();
        self.present_projects();
    }

    pub fn command(&mut self, command: &str, key: Option<&str>) {
        self.revision += 1;
        match command {
            "refresh" => {
                self.refresh_window();
                self.status = "Projects refreshed".into();
            }
            "new-project" => {
                self.project_name.clear();
                self.create_error.clear();
                self.project_root_input = self.controller.project_root().display().to_string();
                self.status = match self.controller.start_create() {
                    Ok(()) => "Choose packages for a new project".into(),
                    Err(error) => format!("Default template failed to load: {error}"),
                };
            }
            "cancel-create" => {
                self.controller.cancel_create();
                self.create_error.clear();
                self.status = "Create canceled".into();
            }
            "template" => {
                if let Some(key) = key {
                    self.status = match self.controller.apply_template(key) {
                        Ok(()) => format!("Applied {key} template"),
                        Err(error) => format!("Template failed: {error}"),
                    };
                }
            }
            "package" => {
                if let Some(key) = key
                    && let Some(row) = self.controller.wizard().rows().iter().find(|row| row.id == key)
                {
                    let enabled = !row.requested;
                    self.status = if self.controller.toggle_package(key, enabled) {
                        format!("{} {key}", if enabled { "Selected" } else { "Removed" })
                    } else {
                        "Package cannot be changed".into()
                    };
                }
            }
            "apply-root" => self.apply_root(PathBuf::from(&self.project_root_input)),
            "browse-root" => self.request_folder(FolderTarget::Root),
            "browse-external" => self.request_folder(FolderTarget::External),
            "add-existing" => {
                self.status = match self.controller.register(PathBuf::from(&self.external_path)) {
                    Ok(project) => {
                        self.external_path.clear();
                        format!("Added {}", project.name)
                    }
                    Err(error) => format!("Add external failed: {error}"),
                };
                self.refresh_window();
            }
            "create-project" => match self.controller.create(&self.project_name) {
                Ok(project) => {
                    self.project_name.clear();
                    self.create_error.clear();
                    self.present_projects();
                    self.status = format!("Created {}", project.name);
                }
                Err(error) => {
                    self.create_error = format!("Create failed: {error}");
                    self.status = self.create_error.clone();
                }
            },
            "open-editor" => {
                self.status = match self.controller.open(self.controller.selected_index()) {
                    Ok(ProjectOpen::Opening) => "Opening project in editor...".into(),
                    Ok(ProjectOpen::AlreadyOpen) => "Already open in editor".into(),
                    Ok(ProjectOpen::NotStarted(reason)) => format!("Open failed: {reason}"),
                    Err(error) => format!("Open failed: {error}"),
                };
                self.refresh_window();
            }
            "reveal" => {
                self.status = match self.controller.reveal(self.controller.selected_index()) {
                    Ok(()) => "Revealed project".into(),
                    Err(error) => format!("Reveal failed: {error}"),
                };
                self.refresh_window();
            }
            // The open dialog answers for the project it names.
            "delete-project" if !self.delete_open => {
                if let Some(project) = self.controller.selection() {
                    let remove = removable_from_list(project.external, project.missing);
                    let trash = movable_to_trash(project.missing);
                    self.delete_request = Some(DeleteRequest {
                        path: project.path.clone(),
                        name: project.name.clone(),
                        message: delete_message(project, remove, trash),
                        remove,
                        trash,
                    });
                    self.delete_open = true;
                }
                self.present_projects();
            }
            _ => {}
        }
    }

    /// The delete dialog's answer for the project `request` asked about,
    /// whichever project is selected by then: the removal chosen, or `None`
    /// for Cancel and for a dialog that failed.
    pub fn delete_result(&mut self, request: DeleteRequest, removal: Option<ProjectRemoval>) {
        self.delete_open = false;
        self.revision += 1;
        let Some(removal) = removal else {
            self.present_projects();
            self.status = "Delete canceled".into();
            return;
        };
        let trash = matches!(removal, ProjectRemoval::Trash);
        let name = &request.name;
        self.status = match self.controller.remove(&request.path, removal, &SystemTrash) {
            Ok(()) => if trash {
                "Moved project to Trash"
            } else {
                "Removed project from list"
            }
            .into(),
            // The project went while the dialog was open.
            Err(LauncherError::ProjectNotListed(_)) => {
                format!("{name} is no longer in the project list")
            }
            Err(LauncherError::ProjectNotFound(_)) => {
                format!("{name}'s folder is already gone; nothing moved to Trash")
            }
            Err(error) if trash => format!("Delete failed: {error}"),
            Err(error) => format!("Remove failed: {error}"),
        };
        self.refresh_window();
    }

    fn request_folder(&mut self, target: FolderTarget) {
        if !self.folder_open {
            self.folder_request = Some(target);
            self.folder_open = true;
        }
    }

    fn apply_root(&mut self, path: PathBuf) {
        self.status = match self.controller.change_project_root(path) {
            Ok(()) => "Project root updated".into(),
            Err(error) => format!("Project root failed: {error}"),
        };
        self.refresh_window();
    }

    pub fn folder_result(&mut self, target: FolderTarget, path: Option<PathBuf>) {
        self.folder_open = false;
        self.revision += 1;
        match (target, path) {
            (FolderTarget::Root, Some(path)) => self.apply_root(path),
            (FolderTarget::External, Some(path)) => {
                self.external_path = path.display().to_string();
                self.status = "External project path selected".into();
            }
            (FolderTarget::Root, None) => {
                self.refresh_window();
                self.status = "Project root browse canceled".into();
            }
            (FolderTarget::External, None) => self.status = "External project browse canceled".into(),
        }
    }
}

/// What each removal the dialog offers does: Remove from List drops only the
/// launcher's entry, and Move to Trash moves the folder to the Trash and
/// drops the entry with it.
fn delete_message(project: &ProjectInfo, remove: bool, trash: bool) -> String {
    let (name, path) = (&project.name, project.path.display());
    match (remove, trash) {
        (true, true) => format!(
            "Remove {name} from the list, or move it to Trash?\n\nRemove from List forgets \
             the project and leaves its folder in place. Move to Trash moves the folder to the \
             Trash:\n{path}"
        ),
        (true, false) => format!(
            "Remove {name} from the list?\n\nIts folder is missing, so only its entry in the \
             list goes:\n{path}"
        ),
        _ => format!(
            "Move {name} to Trash?\n\nIts folder moves to the Trash and the project leaves the \
             list:\n{path}"
        ),
    }
}
