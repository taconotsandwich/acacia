use super::EditorSession;
use crate::package::{FileFact, file_facts};
use crate::presentation::GameViewSize;
#[cfg(feature = "editor-package-acacia-animation3d")]
use crate::state::{AnimationPanelView, ClipSourceView, SkeletonInspectionView};
use crate::{
    recent::{LauncherService, RecentProjectEntry},
    state::EditorPanelSnapshot,
};

/// What the snapshot shows from files the session does not own: another
/// window can rewrite the recents, and any editor the selected animation
/// clip, a package's file facts, or the player settings. A clip is
/// an asset, so the import watcher reports its edits; the recents and the
/// player settings are checked by [`EditorSession::reread_recent_projects`]
/// and [`EditorSession::reread_player_settings`].
pub(super) struct FileFacts {
    recent_projects: Vec<RecentProjectEntry>,
    player_window_size: (u32, u32),
    #[cfg(feature = "editor-package-acacia-animation3d")]
    animation_panel: Option<AnimationPanelView>,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    clip_source: Option<ClipSourceView>,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    skeleton_inspection: Option<SkeletonInspectionView>,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    inspector_skeleton_inspection: Option<SkeletonInspectionView>,
    /// The packages' facts, in package order.
    packages: Vec<Box<dyn FileFact>>,
}

impl FileFacts {
    /// Read the files as they are now.
    pub(super) fn read(session: &EditorSession) -> Self {
        #[cfg(feature = "editor-package-acacia-animation3d")]
        let (clip_source, skeleton_inspection, inspector_skeleton_inspection) = {
            let state = &session.workspace.state;
            let service = session.project_import_service();
            let target = service
                .as_ref()
                .map(|service| service.target())
                .map_err(|error| error.to_string());
            let clip_source = target
                .as_ref()
                .ok()
                .and_then(|target| crate::project::selected_clip_source(state, target));
            let skeleton = crate::project::selected_skeleton_view(state, target.clone());
            let inspector = state.inspector_asset_id().and_then(|id| {
                if state.selected_asset().is_some_and(|asset| asset.id == id) {
                    skeleton.clone()
                } else {
                    crate::project::skeleton_view_for_asset(state, &id, target)
                }
            });
            (clip_source, skeleton, inspector)
        };
        Self {
            recent_projects: session.recent_projects.clone(),
            player_window_size: session.workspace.player_window_size(),
            // Parse the Animation panel here (the session can reach project
            // source files) so its sink reads strict context data straight
            // off the snapshot.
            #[cfg(feature = "editor-package-acacia-animation3d")]
            animation_panel: crate::project::selected_animation_view(&session.workspace.state),
            #[cfg(feature = "editor-package-acacia-animation3d")]
            clip_source,
            #[cfg(feature = "editor-package-acacia-animation3d")]
            skeleton_inspection,
            #[cfg(feature = "editor-package-acacia-animation3d")]
            inspector_skeleton_inspection,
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
            #[cfg(feature = "editor-package-acacia-animation3d")]
            animation_panel: snapshot.animation_panel.clone(),
            #[cfg(feature = "editor-package-acacia-animation3d")]
            clip_source: snapshot.clip_source.clone(),
            #[cfg(feature = "editor-package-acacia-animation3d")]
            skeleton_inspection: snapshot.skeleton_inspection.clone(),
            #[cfg(feature = "editor-package-acacia-animation3d")]
            inspector_skeleton_inspection: snapshot.inspector_skeleton_inspection.clone(),
            packages: file_facts()
                .into_iter()
                .filter_map(|provider| (provider.of)(snapshot))
                .collect(),
        }
    }

    pub(super) fn fill(self, snapshot: &mut EditorPanelSnapshot) {
        snapshot.recent_projects = self.recent_projects;
        snapshot.player_window_size = self.player_window_size;
        #[cfg(feature = "editor-package-acacia-animation3d")]
        {
            snapshot.animation_panel = self.animation_panel;
            snapshot.clip_source = self.clip_source;
            snapshot.skeleton_inspection = self.skeleton_inspection;
            snapshot.inspector_skeleton_inspection = self.inspector_skeleton_inspection;
        }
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

    /// Read the recents again if their file changed since the session last
    /// read it: another window can rewrite it, and a launcher call here does.
    pub(super) fn reread_recents(&mut self) {
        if let Some(recents) = self
            .launcher
            .recent_projects_if_changed(&mut self.recents_stamp)
        {
            self.recent_projects = recents;
        }
    }

    /// Make a launcher call that can rewrite the recents, then read them
    /// again so the next snapshot shows what it wrote.
    pub(super) fn write_recents<T>(&mut self, write: impl FnOnce(&LauncherService) -> T) -> T {
        let result = write(&self.launcher);
        self.reread_recents();
        result
    }

    /// Read the player settings again if their file changed since this last
    /// read them, and report whether the window size they give differs from
    /// the published one, so a caller polling the disk can publish.
    pub fn reread_player_settings(&mut self) -> bool {
        self.workspace.reread_player_settings();
        self.workspace.player_window_size() != self.snapshots.read().snapshot.player_window_size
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
