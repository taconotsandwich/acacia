use std::path::{Path, PathBuf};
use std::task::Waker;

use acacia_core::{GraphicsBackendPreference, Resource};
use acacia_editor_protocol::startup::unix_now_ms;
use acacia_engine_identity::EngineBuildIdentity;
use acacia_launcher::LauncherError;
use acacia_launcher::config::graphics_backend_label;
use acacia_launcher::launch::progress::OpeningOutcome;
use acacia_launcher::presentation::list::{ProjectRow, ProjectSort};
use acacia_launcher::presentation::notices::{self, Notice};
use acacia_launcher::presentation::opening::clock;
use acacia_launcher::presentation::{EditorNews, LauncherController, ProjectRemoval};
use acacia_launcher::store::SystemTrash;

/// The page the launcher shows below its top bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Projects,
    Settings,
}

/// What the folder picker chooses a folder for: the projects folder, the
/// packages folder, a project to import into the list, or a replacement folder
/// for a missing project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderTarget {
    ProjectRoot,
    PackageRoot,
    Import,
    Relocate(PathBuf),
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

/// Draft state for the Rename Project modal dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenameDialogState {
    pub open: bool,
    pub path: PathBuf,
    pub current_name: String,
    pub save_name: String,
    pub draft_name: String,
    pub error: String,
}

pub struct LauncherState {
    pub controller: LauncherController,
    pub templates: Vec<(String, String)>,
    /// The engine build this launcher came from, shown in the top bar and
    /// Settings.
    pub engine: EngineBuildIdentity,
    pub tab: Tab,
    /// Text the Copy button asked for, waiting for the shell to hand it to
    /// the window clipboard.
    pub(crate) clipboard: Option<String>,
    pub status: String,
    pub project_root_input: String,
    pub package_root_input: String,
    pub project_name: String,
    pub create_error: String,
    pub rename: RenameDialogState,
    pub revision: u64,
    pub folder_request: Option<FolderTarget>,
    pub folder_open: bool,
    pub delete_request: Option<DeleteRequest>,
    pub delete_open: bool,
    /// Why no project can be opened, when none can: no editor sits beside
    /// the launcher.
    pub open_blocked: Option<String>,
    /// What the launcher says about itself until each is dismissed, keyed
    /// by the number it was told under.
    pub(crate) notices: Vec<(u64, Notice)>,
    /// What the launcher says about one project, until it is dismissed or
    /// the project opens again.
    pub(crate) project_notices: Vec<(PathBuf, Notice)>,
    told: u64,
    /// How each start the launcher follows stood at the last poll.
    openings: Vec<OpeningStamp>,
}

/// What of a start the launcher shows: the view is built again when one
/// moves on, ends or exits, and every second on the clock of one under way.
#[derive(PartialEq)]
struct OpeningStamp {
    project: PathBuf,
    updated_ms: u64,
    ended: bool,
    exited: bool,
    unreadable: bool,
    second: Option<u64>,
}
impl Resource for LauncherState {}

impl LauncherState {
    pub fn new(
        mut controller: LauncherController,
        templates: Vec<(String, String)>,
        engine: EngineBuildIdentity,
    ) -> Self {
        controller.refresh();
        keep_selection_shown(&mut controller);
        let project_root_input = controller.project_root().display().to_string();
        let package_root_input = controller.package_root().display().to_string();
        Self {
            controller,
            templates,
            engine,
            tab: Tab::Projects,
            clipboard: None,
            project_root_input,
            package_root_input,
            status: "Ready".into(),
            project_name: String::new(),
            create_error: String::new(),
            rename: RenameDialogState::default(),
            revision: 1,
            folder_request: None,
            folder_open: false,
            delete_request: None,
            delete_open: false,
            open_blocked: None,
            notices: Vec::new(),
            project_notices: Vec::new(),
            told: 0,
            openings: Vec::new(),
        }
    }

    /// Wake `waker` whenever work finishing off the frame, such as an editor
    /// reporting how far it got opening a project, has something new to show.
    /// Editors an earlier launcher started that are still opening are
    /// followed from here on.
    pub fn with_waker(mut self, waker: Waker) -> Self {
        self.controller.set_waker(waker);
        self
    }

    /// Say `notice` across the top of the project list until it is
    /// dismissed.
    pub fn tell(&mut self, notice: Notice) {
        self.told += 1;
        self.notices.push((self.told, notice));
        self.revision += 1;
    }

    /// Say `notice` about the project at `path`, in place of what was said
    /// about it before.
    pub fn tell_project(&mut self, path: &Path, notice: Notice) {
        self.forget_project_notice(path);
        self.project_notices.push((path.to_owned(), notice));
        self.revision += 1;
    }

    /// What the launcher says about the project at `path`, while it says it.
    pub(crate) fn project_notice(&self, path: &Path) -> Option<&Notice> {
        self.project_notices
            .iter()
            .find(|(project, _)| project == path)
            .map(|(_, notice)| notice)
    }

    pub(crate) fn forget_project_notice(&mut self, path: &Path) {
        self.project_notices.retain(|(project, _)| project != path);
    }

    /// The notice told under `id`, while it shows.
    pub(crate) fn dismiss_notice(&mut self, id: u64) {
        self.notices.retain(|(told, notice)| *told != id || !notice.dismissable);
    }

    /// The name of the project at `path`, for what the launcher says about
    /// it; one no longer listed goes by its folder.
    pub(crate) fn name_of(&self, path: &Path) -> String {
        self.controller
            .projects()
            .iter()
            .find(|project| project.path == path)
            .map(|project| project.name.clone())
            .or_else(|| path.file_name().map(|name| name.to_string_lossy().into_owned()))
            .unwrap_or_else(|| path.display().to_string())
    }

    pub fn poll(&mut self) {
        for (path, news) in self.controller.take_news() {
            let name = self.name_of(&path);
            self.status = match news {
                EditorNews::Ended(OpeningOutcome::Ready) => {
                    let took = self
                        .controller
                        .opening(&path)
                        .map(|progress| format!(" in {}", clock(progress.elapsed_ms(unix_now_ms()))))
                        .unwrap_or_default();
                    format!("Opened {name}{took}")
                }
                EditorNews::Ended(OpeningOutcome::Cancelled) => {
                    format!("Stopped the editor for {name}")
                }
                // A start that went wrong stays on its row and in its panel,
                // and a crash in the project's notice, so the status line,
                // which only confirms, does not say it again.
                EditorNews::Ended(_) => String::new(),
                EditorNews::Closed { crash: None } => format!("{name} closed"),
                EditorNews::Closed { crash: Some(crash) } => {
                    let notice = notices::editor_crashed(&name, &crash, self.controller.startup_log(&path));
                    self.tell_project(&path, notice);
                    String::new()
                }
            };
            self.revision += 1;
        }
        let second = unix_now_ms() / 1000;
        let openings: Vec<_> = self
            .controller
            .openings()
            .map(|(project, progress)| OpeningStamp {
                project: project.to_owned(),
                updated_ms: progress.updated_ms(),
                ended: progress.outcome.is_some(),
                exited: progress.exited,
                unreadable: progress.read_error.is_some(),
                second: progress.outcome.is_none().then_some(second),
            })
            .collect();
        if openings == self.openings {
            return;
        }
        // An editor that exits leaves Running, and its start is forgotten
        // unless it failed.
        let exited = openings
            .iter()
            .any(|opening| opening.exited && !self.openings.contains(opening));
        self.openings = openings;
        if exited {
            self.controller.refresh();
        }
        self.revision += 1;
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

    /// Order the project list by the sort the select names `key`.
    pub fn choose_sort(&mut self, key: &str) {
        if let Some(sort) = ProjectSort::ALL.into_iter().find(|sort| sort.name() == key) {
            self.controller.sort_projects(sort);
            self.revision += 1;
        }
    }

    /// Narrow the project list to the projects matching `filter`, moving the
    /// selection to the first one shown when the filter hides it.
    pub fn filter_projects(&mut self, filter: &str) {
        self.controller.filter_projects(filter);
        keep_selection_shown(&mut self.controller);
    }

    /// Rescan the projects on disk, keeping the selection on a row the list
    /// shows. What the projects folder field holds stays as typed.
    pub fn rescan(&mut self) {
        self.controller.refresh();
        keep_selection_shown(&mut self.controller);
        self.revision += 1;
    }

    /// Whether an editor has the project at `path` open, or is still starting
    /// on it.
    pub(crate) fn editor_busy(&self, path: &Path) -> bool {
        let opening = self
            .controller
            .opening(path)
            .is_some_and(|progress| progress.outcome.is_none());
        opening || self.controller.editor_open(path).is_some()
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
    pub(crate) fn present_projects(&mut self) {
        self.project_root_input = self.controller.project_root().display().to_string();
    }

    /// Slint's `refresh_window`: rescan the projects, then redraw them.
    pub(crate) fn refresh_window(&mut self) {
        self.controller.refresh();
        self.present_projects();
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
            Err(error) if trash => {
                self.tell_project(&request.path, notices::trash_failed(name, &error));
                format!("Delete failed: {error}")
            }
            Err(error) => format!("Remove failed: {error}"),
        };
        self.refresh_window();
    }

    pub(crate) fn request_folder(&mut self, target: FolderTarget) {
        if !self.folder_open {
            self.folder_request = Some(target);
            self.folder_open = true;
        }
    }

    pub(crate) fn apply_root(&mut self, path: PathBuf) {
        self.status = match self.controller.change_project_root(path) {
            Ok(()) => "Project root updated".into(),
            Err(error) => format!("Project root failed: {error}"),
        };
        self.refresh_window();
    }

    /// Make `path` the packages folder, and show the folder in use in its
    /// field, whether that is `path` or, when it is refused, the one before.
    pub(crate) fn apply_package_root(&mut self, path: PathBuf) {
        self.status = match self.controller.change_package_root(path) {
            Ok(()) => "Package root updated".into(),
            Err(error) => format!("Package root failed: {error}"),
        };
        self.package_root_input = self.controller.package_root().display().to_string();
    }

    pub fn folder_result(&mut self, target: FolderTarget, path: Option<PathBuf>) {
        self.folder_open = false;
        self.revision += 1;
        match (target, path) {
            (FolderTarget::ProjectRoot, Some(path)) => self.apply_root(path),
            (FolderTarget::PackageRoot, Some(path)) => self.apply_package_root(path),
            (FolderTarget::Import, Some(path)) => {
                self.status = match self.controller.register(path.clone()) {
                    Ok(project) => format!("Imported {}", project.name),
                    Err(error) => {
                        self.tell(notices::import_failed(&path, &error));
                        format!("Import failed: {error}")
                    }
                };
                // Slint rescans after an add, failed or not.
                self.refresh_window();
            }
            (FolderTarget::Relocate(old), Some(path)) => {
                self.status = match self.controller.relocate(&old, path.clone()) {
                    Ok(project) => format!("Located {}", project.name),
                    Err(error) => {
                        self.tell(notices::import_failed(&path, &error));
                        format!("Locate failed: {error}")
                    }
                };
                self.refresh_window();
            }
            (FolderTarget::ProjectRoot, None) => {
                self.refresh_window();
                self.status = "Project root browse canceled".into();
            }
            (FolderTarget::PackageRoot, None) => self.status = "Package root browse canceled".into(),
            (FolderTarget::Import, None) => self.status = "Import canceled".into(),
            (FolderTarget::Relocate(_), None) => self.status = "Locate canceled".into(),
        }
    }
}

/// Select the project the list shows first, unless it shows the selected one.
fn keep_selection_shown(controller: &mut LauncherController) {
    let shown: Vec<PathBuf> = controller
        .project_rows()
        .into_iter()
        .filter_map(|row| match row {
            ProjectRow::Project { project, .. } => Some(project.path.clone()),
            ProjectRow::Header { .. } => None,
        })
        .collect();
    let selected = controller.selection().map(|project| &project.path);
    let kept = shown.iter().find(|path| Some(*path) == selected).or(shown.first());
    let index = kept.and_then(|path| controller.projects().iter().position(|project| &project.path == path));
    controller.select(index.map_or(-1, |index| index as i32));
}
