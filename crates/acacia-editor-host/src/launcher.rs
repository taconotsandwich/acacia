//! The launcher's files as an editor session keeps its projects in them.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use acacia_editor::launcher::{EditorStart, RecentProjectEntry, SessionLauncher, StartedEditor};
use acacia_editor_protocol::routes::LauncherRoute;
use acacia_editor_protocol::{EditorHostError, EditorHostRequest, EditorHostResponse, EditorHostValue};
use acacia_launcher::LauncherError;
use acacia_launcher::config::LauncherConfig;
use acacia_launcher::project::{clear_recent_projects, prune_recent_projects, recent_projects, record_opened_project};
use acacia_launcher::routes;
use acacia_launcher::store::LauncherStore;
use acacia_paths::AcaciaPaths;

/// Answers a session from the settings and the state the launcher keeps in
/// the user's folders.
#[derive(Clone, Debug)]
pub struct StoreLauncher {
    store: LauncherStore,
}

impl StoreLauncher {
    pub fn new(paths: AcaciaPaths) -> Self {
        Self {
            store: LauncherStore::new(paths),
        }
    }

    /// The launcher of the user who runs this program.
    pub fn discover() -> Result<Self, LauncherError> {
        Ok(Self {
            store: LauncherStore::discover()?,
        })
    }

    fn change<T>(
        &self,
        change: impl FnOnce(&LauncherStore, &mut LauncherConfig) -> Result<T, LauncherError>,
    ) -> Result<T, EditorHostError> {
        let mut config = self.store.load_config()?.config;
        Ok(change(&self.store, &mut config)?)
    }
}

impl SessionLauncher for StoreLauncher {
    fn dispatch(&self, route: LauncherRoute, request: &EditorHostRequest) -> EditorHostResponse {
        routes::dispatch(&self.store, route, request, &AtomicBool::new(false))
    }

    fn start_editor(&self, request: &EditorHostRequest) -> Result<Box<dyn EditorStart>, EditorHostError> {
        let starting = routes::start_editor(&self.store, request)?;
        Ok(Box::new(move |stop: &AtomicBool, report: &dyn Fn(f32, &str)| {
            let started = starting.follow(stop, report)?;
            Ok(StartedEditor {
                message: started.to_string(),
                result: routes::started_editor_value(&started),
            })
        }))
    }

    fn recents_file(&self) -> PathBuf {
        self.store.state_path()
    }

    fn recent_projects(&self) -> Vec<RecentProjectEntry> {
        recent_projects(&self.store)
            .into_iter()
            .map(|project| RecentProjectEntry {
                name: project.name,
                path: project
                    .path
                    .canonicalize()
                    .unwrap_or(project.path)
                    .display()
                    .to_string(),
            })
            .collect()
    }

    fn record_opened_project(&self, project: &Path) -> Result<EditorHostValue, EditorHostError> {
        self.change(|store, config| record_opened_project(store, config, project))
            .map(|project| routes::project_value(&project))
    }

    fn prune_recent_projects(&self) -> Result<(), EditorHostError> {
        self.change(prune_recent_projects)
    }

    fn clear_recent_projects(&self) -> Result<(), EditorHostError> {
        self.change(clear_recent_projects)
    }
}

#[cfg(test)]
#[path = "tests/launcher.rs"]
pub(crate) mod tests;
