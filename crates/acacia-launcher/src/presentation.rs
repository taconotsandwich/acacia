use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::Waker;

use acacia_core::GraphicsBackendPreference;
use acacia_editor_protocol::editor_lock::{OpenEditor, find_editor};
use acacia_editor_protocol::startup::snapshot::{StartupSnapshot, StartupVerdict, StepDuration};
use acacia_editor_protocol::startup::{StartupFiles, unix_now_ms};
use acacia_engine_packages::EditorPackageBuildManifest;

use crate::LauncherError;
use crate::config::{LauncherConfig, set_graphics_backend};
use crate::launch::progress::{OpeningOutcome, OpeningProgress, read_history};
use crate::launch::watch::{EditorProcess, Followed, follow_start, wait_exit};
use crate::launch::{Launch, launch_project, log_path};
use crate::project::{
    ProjectInfo, expand_user_path, register_project, rename_project, reveal_project,
    scan_projects_with_editor_manifest, set_package_root, set_project_root,
};
use crate::sessions::{delete_project, editor_running, ensure_closed, unregister_project};
use crate::store::{LauncherStore, Trash};

pub mod list;
pub mod notices;
pub mod opening;
mod wizard;
pub use wizard::{PackageChoiceRow, ProjectWizard};

use list::{EditorOpen, ProjectList, ProjectRow, ProjectSort};

pub struct LauncherController {
    store: LauncherStore,
    config: LauncherConfig,
    editor_manifest: Option<EditorPackageBuildManifest>,
    projects: Vec<ProjectInfo>,
    selected: Option<PathBuf>,
    list: ProjectList,
    wizard: ProjectWizard,
    openings: BTreeMap<PathBuf, Opening>,
    news: Arc<Mutex<Vec<(PathBuf, EditorNews)>>>,
    waker: Arc<Mutex<Waker>>,
}

/// An editor start the launcher follows, from a thread of its own, and the
/// editor after it.
struct Opening {
    progress: Arc<Mutex<OpeningProgress>>,
    stop: Arc<AtomicBool>,
    /// How long each step took the last time the project opened, read when
    /// this start began.
    history: Vec<StepDuration>,
}

/// An editor to follow, where it reports its start, and its log from where
/// this start begins.
struct Watched {
    files: StartupFiles,
    log: PathBuf,
    log_start: u64,
    editor: EditorProcess,
}

/// What happened to an editor the launcher follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorNews {
    /// Its start ended so.
    Ended(OpeningOutcome),
    /// The editor of a project that opened has closed. `crash` says how it
    /// exited when it did not exit cleanly.
    Closed { crash: Option<String> },
}

pub enum ProjectRemoval {
    Unregister,
    Trash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectOpen {
    /// The editor is opening the project, and the launcher follows it.
    Opening,
    /// An editor has the project open already.
    AlreadyOpen,
    /// The editor could not be started, for this reason.
    NotStarted(String),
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
            list: ProjectList::default(),
            wizard: ProjectWizard::default(),
            openings: BTreeMap::new(),
            news: Arc::default(),
            waker: Arc::new(Mutex::new(Waker::noop().clone())),
        }
    }
    /// Wake `waker` whenever an editor the launcher follows has something new
    /// to show.
    pub fn set_waker(&mut self, waker: Waker) {
        *self.waker.lock().unwrap() = waker;
    }
    pub fn project_root(&self) -> &Path {
        &self.config.project_root
    }
    /// The folder new packages go in.
    pub fn package_root(&self) -> &Path {
        &self.config.package_root
    }
    pub fn graphics_backend(&self) -> GraphicsBackendPreference {
        self.config.graphics_backend
    }
    pub fn projects(&self) -> &[ProjectInfo] {
        &self.projects
    }
    pub fn list(&self) -> &ProjectList {
        &self.list
    }
    pub fn filter_projects(&mut self, filter: &str) {
        self.list.filter = filter.to_owned();
    }
    pub fn sort_projects(&mut self, sort: ProjectSort) {
        self.list.sort = sort;
    }
    /// The list's rows, each project asking whether an editor has it open
    /// now.
    pub fn project_rows(&self) -> Vec<ProjectRow<'_>> {
        self.list
            .rows(&self.projects, |project| self.editor_open(&project.path))
    }
    /// The editor that has the project at `path` open, if one does. A start
    /// the launcher follows answers until its editor exits: an editor still
    /// opening, or whose start ended without opening, has nothing open. Any
    /// other editor counts by its session or its lock.
    pub fn editor_open(&self, path: &Path) -> Option<EditorOpen> {
        if let Some(progress) = self.opening(path) {
            if progress.outcome != Some(OpeningOutcome::Ready) {
                return None;
            }
            if !progress.exited {
                return Some(EditorOpen {
                    since_ms: progress.snapshot.as_ref().and_then(ready_at),
                });
            }
        }
        let running = editor_running(&self.config, path).unwrap_or(false);
        running.then(|| EditorOpen {
            since_ms: self.opened_at(path),
        })
    }
    /// When the editor that holds the lock of the project at `path` finished
    /// opening it, if it reports its start.
    fn opened_at(&self, path: &Path) -> Option<u64> {
        let editor = find_editor(path).ok()??.record?;
        let snapshot = self.store.startup_files(path).read_current().ok()??;
        (snapshot.pid == editor.pid).then(|| ready_at(&snapshot))?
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
    pub fn select(&mut self, index: i32) {
        self.selected = self.projects.get(index as usize).map(|project| project.path.clone());
    }
    /// Take the projects other programs listed or removed, scan them all
    /// again, and follow the editors that have them open.
    pub fn refresh(&mut self) {
        // Reading the files again also forgets the editors that have exited
        // since. When that fails the list stays as it was, and every reader
        // checks the pid before trusting a session anyway.
        let _ = self.store.reload(&mut self.config);
        // A start is kept while its editor runs. One that did not open stays
        // after the editor is gone, so it can still be read, until it is
        // dismissed or the project is opened again.
        self.openings.retain(|_, opening| {
            let progress = opening.progress.lock().unwrap();
            !progress.exited
                || !matches!(
                    progress.outcome,
                    Some(OpeningOutcome::Ready | OpeningOutcome::Cancelled)
                )
        });
        self.projects = scan_projects_with_editor_manifest(&self.config, self.editor_manifest.as_ref());
        if self.selection().is_none() {
            self.selected = None;
        }
        self.reattach();
    }
    pub fn change_project_root(&mut self, path: PathBuf) -> Result<(), LauncherError> {
        set_project_root(&self.store, &mut self.config, path)?;
        self.refresh();
        Ok(())
    }
    /// Make `path` the folder new packages go in. The list holds no packages,
    /// so it stays as it is.
    pub fn change_package_root(&mut self, path: PathBuf) -> Result<(), LauncherError> {
        set_package_root(&self.store, &mut self.config, path)
    }
    pub fn change_graphics_backend(&mut self, backend: GraphicsBackendPreference) -> Result<(), LauncherError> {
        set_graphics_backend(&self.store, &mut self.config, backend)
    }
    /// Add the project at `path` to the list and select it.
    pub fn register(&mut self, path: PathBuf) -> Result<ProjectInfo, LauncherError> {
        let project = register_project(&self.store, &mut self.config, path)?;
        self.selected = Some(project.path.clone());
        self.refresh();
        Ok(project)
    }

    /// Replace a missing or moved entry at `old_path` with `new_path` and
    /// select it. Validates `new_path` before dropping `old_path` so an
    /// invalid pick leaves the existing entry in the list.
    pub fn relocate(&mut self, old_path: &Path, new_path: PathBuf) -> Result<ProjectInfo, LauncherError> {
        let old_path = expand_user_path(old_path)?;
        ensure_closed(&self.config, &old_path)?;
        let project = register_project(&self.store, &mut self.config, new_path)?;
        if project.path != old_path {
            unregister_project(&self.store, &mut self.config, &old_path)?;
        }
        self.selected = Some(project.path.clone());
        self.refresh();
        Ok(project)
    }
    /// Remove the project at `path` as `removal` says, from the projects on
    /// disk now, whichever project is selected by then. The selection stays
    /// unless it was that project.
    pub fn remove<T: Trash>(&mut self, path: &Path, removal: ProjectRemoval, trash: &T) -> Result<(), LauncherError> {
        self.refresh();
        if !self.projects.iter().any(|project| project.path == path) {
            return Err(LauncherError::ProjectNotListed(path.display().to_string()));
        }
        match removal {
            ProjectRemoval::Unregister => unregister_project(&self.store, &mut self.config, path)?,
            // A folder that has gone is not found, and stays in the list.
            ProjectRemoval::Trash => delete_project(&self.store, &mut self.config, path, trash)?,
        }
        self.refresh();
        Ok(())
    }
    /// Rename a closed project at `path` by renaming its `<name>.acaprj`
    /// manifest without touching its folder, then refresh the list.
    pub fn rename_project(
        &mut self,
        path: &Path,
        new_name: &str,
    ) -> Result<acacia_project::manifest::ProjectRenameResult, LauncherError> {
        let result = rename_project(&self.store, &mut self.config, path, new_name)?;
        self.refresh();
        Ok(result)
    }

    pub fn reveal(&self, index: i32) -> Result<(), LauncherError> {
        let project = self
            .projects
            .get(index as usize)
            .ok_or(LauncherError::NoProjectSelected)?;
        reveal_project(&project.path)
    }
    /// Start the editor on the project at `index`, and follow its start. A
    /// project the editor is opening already is left to it.
    pub fn open(&mut self, index: i32) -> Result<ProjectOpen, LauncherError> {
        let path = self
            .projects
            .get(index as usize)
            .ok_or(LauncherError::NoProjectSelected)?
            .path
            .clone();
        if self
            .openings
            .get(&path)
            .is_some_and(|opening| opening.progress.lock().unwrap().outcome.is_none())
        {
            return Ok(ProjectOpen::Opening);
        }
        let history = read_history(&self.store.startup_files(&path));
        let opened = match launch_project(&self.store, &mut self.config, &path) {
            Ok(Launch::Started(launch)) => {
                self.follow(
                    path,
                    Watched {
                        files: launch.files,
                        log: launch.log_path,
                        log_start: launch.log_start,
                        editor: EditorProcess::Spawned(launch.child),
                    },
                    OpeningProgress::new(true, unix_now_ms()),
                    history,
                );
                ProjectOpen::Opening
            }
            Ok(Launch::AlreadyOpen(_)) => ProjectOpen::AlreadyOpen,
            Err(error) => {
                let reason = error.to_string();
                self.openings.insert(
                    path,
                    Opening {
                        progress: Arc::new(Mutex::new(OpeningProgress::not_started(reason.clone(), unix_now_ms()))),
                        stop: Arc::default(),
                        history,
                    },
                );
                ProjectOpen::NotStarted(reason)
            }
        };
        // The project moved to the top of the recent ones, or changed on disk
        // since the last scan.
        self.refresh();
        Ok(opened)
    }

    /// The start of the editor opening `path`, while the launcher follows it
    /// or until a start that did not open is dismissed.
    pub fn opening(&self, path: &Path) -> Option<OpeningProgress> {
        let opening = self.openings.get(path)?;
        Some(opening.progress.lock().unwrap().clone())
    }

    /// Every start the launcher follows, by the project it opens.
    pub fn openings(&self) -> impl Iterator<Item = (&Path, OpeningProgress)> {
        self.openings
            .iter()
            .map(|(project, opening)| (project.as_path(), opening.progress.lock().unwrap().clone()))
    }

    /// The log of the editor opening `path`, once there is one.
    pub fn startup_log(&self, path: &Path) -> Option<PathBuf> {
        Some(log_path(&self.store, path)).filter(|log| log.is_file())
    }

    /// Show the log of the editor opening `path` in the file manager.
    pub fn reveal_startup_log(&self, path: &Path) -> Result<(), LauncherError> {
        reveal_project(log_path(&self.store, path))
    }

    /// How long each step took the last time the project at `path` opened,
    /// for the start the launcher follows.
    pub fn last_startup(&self, path: &Path) -> &[StepDuration] {
        self.openings.get(path).map_or(&[], |opening| &opening.history)
    }

    /// Stop the editor of the start of `path`: cancel a start under way, or
    /// close an editor whose start failed or cannot be followed. Only an
    /// editor this launcher started can be stopped, and not once its project
    /// opened; the answer says whether this one could.
    pub fn stop_editor(&self, path: &Path) -> bool {
        let Some(opening) = self.openings.get(path) else {
            return false;
        };
        let progress = opening.progress.lock().unwrap();
        let stoppable = progress.cancellable && !progress.exited && progress.outcome != Some(OpeningOutcome::Ready);
        if stoppable {
            opening.stop.store(true, Ordering::Relaxed);
        }
        stoppable
    }

    /// Forget a start that ended, so its project shows no outcome.
    pub fn dismiss(&mut self, path: &Path) {
        if self
            .openings
            .get(path)
            .is_some_and(|opening| opening.progress.lock().unwrap().outcome.is_some())
        {
            self.openings.remove(path);
        }
    }

    /// What happened to the editors the launcher follows since the last call.
    pub fn take_news(&mut self) -> Vec<(PathBuf, EditorNews)> {
        std::mem::take(&mut *self.news.lock().unwrap())
    }

    /// Follow the editors this launcher did not start on the listed projects,
    /// found by the lock each holds. One still starting is followed as it
    /// reports, and cannot be cancelled from here; one that opened is
    /// followed until it closes. An editor no launcher started reports no
    /// start, so it counts as open; the snapshot beside it is another
    /// editor's. A start that failed, or whose snapshot cannot be read, is
    /// not followed.
    fn reattach(&mut self) {
        let paths: Vec<PathBuf> = self
            .projects
            .iter()
            .map(|project| project.path.clone())
            .filter(|path| !self.openings.contains_key(path))
            .collect();
        for path in paths {
            let Ok(Some(OpenEditor { record: Some(editor) })) = find_editor(&path) else {
                continue;
            };
            let files = self.store.startup_files(&path);
            let mut progress = OpeningProgress::new(false, unix_now_ms());
            match files.read_current() {
                Ok(Some(snapshot)) if snapshot.pid == editor.pid => {
                    match snapshot.verdict {
                        None => {}
                        Some(StartupVerdict::Ready { .. }) => {
                            progress.outcome = Some(OpeningOutcome::Ready);
                        }
                        Some(StartupVerdict::Failed { .. }) => continue,
                    }
                    progress.snapshot = Some(snapshot);
                }
                Ok(_) => progress.outcome = Some(OpeningOutcome::Ready),
                Err(_) => continue,
            }
            let history = read_history(&files);
            let log = log_path(&self.store, &path);
            self.follow(
                path,
                Watched {
                    files,
                    log,
                    log_start: 0,
                    editor: EditorProcess::Attached,
                },
                progress,
                history,
            );
        }
    }

    fn follow(&mut self, project: PathBuf, watched: Watched, progress: OpeningProgress, history: Vec<StepDuration>) {
        let Watched {
            files,
            log,
            log_start,
            mut editor,
        } = watched;
        let progress = Arc::new(Mutex::new(progress));
        let stop = Arc::new(AtomicBool::new(false));
        self.openings.insert(
            project.clone(),
            Opening {
                progress: progress.clone(),
                stop: stop.clone(),
                history,
            },
        );
        let news = self.news.clone();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let wake = || waker.lock().unwrap().wake_by_ref();
            let known = progress.lock().unwrap().outcome.clone();
            let outcome = match known {
                Some(outcome) => outcome,
                None => {
                    let followed = Followed {
                        project: &project,
                        files: &files,
                        log: &log,
                        log_start,
                        stop: &stop,
                        progress: &progress,
                        wake: &wake,
                    };
                    let outcome = follow_start(&followed, &mut editor);
                    news.lock()
                        .unwrap()
                        .push((project.clone(), EditorNews::Ended(outcome.clone())));
                    wake();
                    outcome
                }
            };
            if progress.lock().unwrap().exited {
                return;
            }
            let crash = wait_exit(&project, &mut editor, &stop);
            progress.lock().unwrap().exited = true;
            if outcome == OpeningOutcome::Ready {
                news.lock().unwrap().push((project, EditorNews::Closed { crash }));
            }
            wake();
        });
    }
}

/// When the editor of `snapshot` finished opening its project.
fn ready_at(snapshot: &StartupSnapshot) -> Option<u64> {
    match snapshot.verdict {
        Some(StartupVerdict::Ready { at_ms }) => Some(at_ms),
        _ => None,
    }
}

/// Whether the launcher offers "Remove from List" for a project with these
/// flags. Removing from the list never touches disk: external and missing
/// projects drop their known/recent entries, and projects under the project
/// root are also persisted as excluded so discovery skips them until imported
/// again.
pub fn removable_from_list(_external: bool, _missing: bool) -> bool {
    true
}

/// Whether the delete dialog should offer "Move to Trash": only while the
/// folder still exists on disk, since there is nothing to trash for a missing
/// folder.
pub fn movable_to_trash(missing: bool) -> bool {
    !missing
}

#[cfg(test)]
#[path = "tests/presentation/mod.rs"]
mod tests;
