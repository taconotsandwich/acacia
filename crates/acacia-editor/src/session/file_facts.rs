use acacia_fs::file_stamp::read_if_changed;

use super::EditorSession;
use super::play::ProjectPlanNames;
use crate::package::{FileFact, file_facts};
use crate::presentation::GameViewSize;
use crate::{
    launcher::RecentProjectEntry,
    state::{ConsoleEntry, EditorPanelSnapshot},
};

/// What the snapshot shows from files the session does not own: another
/// window can rewrite the recents, and any editor a package's file facts,
/// the player settings or the project's plans. A package's facts come from
/// assets, so the import watcher reports their edits; the recents, the player
/// settings and the plans are checked by
/// [`EditorSession::reread_recent_projects`],
/// [`EditorSession::reread_player_settings`] and
/// [`EditorSession::reread_play_plans`]. The engine packages of a viewed role
/// stay with the session's role view, which reads them here.
pub(super) struct FileFacts {
    recent_projects: Vec<RecentProjectEntry>,
    player_window_size: (u32, u32),
    project_plans: ProjectPlanNames,
    /// The packages' facts, in package order.
    packages: Vec<Box<dyn FileFact>>,
}

impl FileFacts {
    /// Read the files as they are now.
    pub(super) fn read(session: &EditorSession) -> Self {
        session.reread_role_packages();
        Self {
            recent_projects: session.recent_projects.clone(),
            player_window_size: session.workspace.player_window_size(),
            project_plans: session.workspace.project_plans().clone(),
            packages: file_facts()
                .into_iter()
                .filter_map(|provider| (provider.read)(session))
                .collect(),
        }
    }

    /// The facts `snapshot` shows.
    #[cfg(any(test, feature = "test-support"))]
    fn of(snapshot: &EditorPanelSnapshot) -> Self {
        Self {
            recent_projects: snapshot.recent_projects.clone(),
            player_window_size: snapshot.player_window_size,
            project_plans: snapshot.play_plans.of_project(),
            packages: file_facts()
                .into_iter()
                .filter_map(|provider| (provider.of)(snapshot))
                .collect(),
        }
    }

    pub(super) fn fill(self, session: &EditorSession, snapshot: &mut EditorPanelSnapshot) {
        snapshot.recent_projects = self.recent_projects;
        snapshot.player_window_size = self.player_window_size;
        snapshot.play_plans = session.shown_play_plans(self.project_plans);
        // A package's fact goes on top of the core ones, in package order.
        // The packages that fill the Timeline panel exclude each other by
        // asset type, so this order shows in no snapshot.
        for fact in self.packages {
            fact.fill(snapshot);
        }
    }
}

impl EditorSession {
    /// Read the recents again if their file changed since this last read
    /// them, and report whether they differ from the published ones, so a
    /// caller polling the disk can publish.
    pub fn reread_recent_projects(&mut self) -> bool {
        self.reread_recents();
        self.recent_projects != self.snapshots.read().snapshot.recent_projects
    }

    /// Take any recent projects or forgetting failures the launcher finished
    /// on another thread, without touching the disk, and report whether the
    /// recent projects or the console changed against the published snapshot.
    pub fn take_launcher_updates(&mut self) -> (bool, bool) {
        let (recents, failures) = {
            let Some(launcher) = self.launcher.get() else {
                return (false, false);
            };
            let recents = launcher.take_recent_projects();
            let mut failures = Vec::new();
            while let Some(error) = launcher.take_forget_error() {
                failures.push(error);
            }
            (recents, failures)
        };
        let console_changed = !failures.is_empty();
        if let Some(recents) = recents {
            self.recent_projects = recents;
        }
        for error in failures {
            self.push_console_entry(ConsoleEntry::error(
                format!("Could not forget the recent projects: {}", error.message),
                "project",
            ));
        }
        let recents_changed = self.recent_projects != self.snapshots.read().snapshot.recent_projects;
        (recents_changed, console_changed)
    }

    /// Read the recents again if their file changed since the session last
    /// read it: another window can rewrite it, and a launcher call here does.
    pub(crate) fn reread_recents(&mut self) {
        if let Some(launcher) = self.launcher.get() {
            read_if_changed(&launcher.recents_file(), &mut self.recents_stamp, |_| {
                launcher.request_recent_projects();
            });
        }
        let _ = self.take_launcher_updates();
    }

    /// Read the player settings again if their file changed since this last
    /// read them, and report whether the window size they give differs from
    /// the published one, so a caller polling the disk can publish.
    pub fn reread_player_settings(&mut self) -> bool {
        self.workspace.reread_player_settings();
        self.workspace.player_window_size() != self.snapshots.read().snapshot.player_window_size
    }

    /// Read the project's plans again if its `<name>.acaprj` changed since this
    /// last read it, and report whether their names differ from the published
    /// ones, so a caller polling the disk can publish.
    pub fn reread_play_plans(&mut self) -> bool {
        self.workspace.reread_play_plans();
        *self.workspace.project_plans() != self.snapshots.read().snapshot.play_plans.of_project()
    }

    /// The sizes the Game View offers, from the player settings the published
    /// snapshot shows.
    pub fn game_view_sizes(&self) -> Vec<GameViewSize> {
        self.presentation
            .game_view
            .offered_sizes(self.snapshots.read().snapshot.player_window_size)
    }

    /// The size the Game View gives the game: the chosen one of
    /// [`Self::game_view_sizes`], or a free size when none is chosen.
    pub fn game_view_size(&self) -> GameViewSize {
        self.presentation
            .game_view
            .size(self.snapshots.read().snapshot.player_window_size)
            .unwrap_or(GameViewSize::Free)
    }

    /// The current snapshot showing what the published one shows from
    /// files, built without touching the disk, so a test build can compare
    /// it with the published one exactly.
    #[cfg(any(test, feature = "test-support"))]
    pub fn snapshot_from_published_files(&self) -> EditorPanelSnapshot {
        self.build_snapshot(FileFacts::of(&self.snapshots.read().snapshot))
    }
}
