use super::EditorSession;
use crate::presentation::GameViewSize;
#[cfg(any(
    feature = "editor-package-acacia-timeline",
    feature = "editor-package-acacia-tweening"
))]
use crate::state::TimelinePanelView;
#[cfg(feature = "editor-package-acacia-animation3d")]
use crate::state::{AnimationPanelView, ClipSourceView, SkeletonInspectionView};
use crate::{
    recent::{LauncherService, RecentProjectEntry},
    state::EditorPanelSnapshot,
};

/// What the snapshot shows from files the session does not own: another
/// window can rewrite the recents, and any editor the selected timeline or
/// animation clip or the player settings. A clip is an asset, so the import
/// watcher reports its edits; the recents and the player settings are
/// checked by [`EditorSession::reread_recent_projects`] and
/// [`EditorSession::reread_player_settings`].
pub(super) struct FileFacts {
    #[cfg(feature = "editor-package-acacia-tweening")]
    tween_preview_fields: Vec<crate::state::InspectorField>,
    recent_projects: Vec<RecentProjectEntry>,
    player_window_size: (u32, u32),
    #[cfg(any(
        feature = "editor-package-acacia-timeline",
        feature = "editor-package-acacia-tweening"
    ))]
    timeline_panel: Option<TimelinePanelView>,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    animation_panel: Option<AnimationPanelView>,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    clip_source: Option<ClipSourceView>,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    skeleton_inspection: Option<SkeletonInspectionView>,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    inspector_skeleton_inspection: Option<SkeletonInspectionView>,
}

impl FileFacts {
    /// Read the files as they are now.
    pub(super) fn read(session: &EditorSession) -> Self {
        #[cfg(any(
            feature = "editor-package-acacia-timeline",
            feature = "editor-package-acacia-tweening"
        ))]
        let timeline_panel = selected_timeline_panel(session);
        #[cfg(feature = "editor-package-acacia-tweening")]
        let (timeline_panel, tween_preview_fields) = {
            let mut timeline_panel = timeline_panel;
            let fields = timeline_panel
                .as_mut()
                .filter(|view| view.is_tween)
                .map(|view| session.read_tween_preview(view))
                .unwrap_or_default();
            (timeline_panel, fields)
        };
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
            #[cfg(feature = "editor-package-acacia-tweening")]
            tween_preview_fields,
            recent_projects: session.recent_projects.clone(),
            player_window_size: session.workspace.player_window_size(),
            // The Timeline and Animation panels bind against different
            // selected `.acaciadata` types. Parse them here (the session can
            // reach project source files) so the panel sinks read strict
            // context data straight off the snapshot.
            #[cfg(any(
                feature = "editor-package-acacia-timeline",
                feature = "editor-package-acacia-tweening"
            ))]
            timeline_panel,
            #[cfg(feature = "editor-package-acacia-animation3d")]
            animation_panel: crate::project::selected_animation_view(&session.workspace.state),
            #[cfg(feature = "editor-package-acacia-animation3d")]
            clip_source,
            #[cfg(feature = "editor-package-acacia-animation3d")]
            skeleton_inspection,
            #[cfg(feature = "editor-package-acacia-animation3d")]
            inspector_skeleton_inspection,
        }
    }

    /// The facts `snapshot` shows.
    #[cfg(any(test, feature = "test-support"))]
    fn of(snapshot: &EditorPanelSnapshot) -> Self {
        Self {
            #[cfg(feature = "editor-package-acacia-tweening")]
            tween_preview_fields: snapshot
                .inspector_fields
                .iter()
                .filter(|field| field.field_key.starts_with("tween-preview:"))
                .cloned()
                .collect(),
            recent_projects: snapshot.recent_projects.clone(),
            player_window_size: snapshot.player_window_size,
            #[cfg(any(
                feature = "editor-package-acacia-timeline",
                feature = "editor-package-acacia-tweening"
            ))]
            timeline_panel: snapshot.timeline_panel.clone(),
            #[cfg(feature = "editor-package-acacia-animation3d")]
            animation_panel: snapshot.animation_panel.clone(),
            #[cfg(feature = "editor-package-acacia-animation3d")]
            clip_source: snapshot.clip_source.clone(),
            #[cfg(feature = "editor-package-acacia-animation3d")]
            skeleton_inspection: snapshot.skeleton_inspection.clone(),
            #[cfg(feature = "editor-package-acacia-animation3d")]
            inspector_skeleton_inspection: snapshot.inspector_skeleton_inspection.clone(),
        }
    }

    pub(super) fn fill(self, snapshot: &mut EditorPanelSnapshot) {
        snapshot.recent_projects = self.recent_projects;
        snapshot.player_window_size = self.player_window_size;
        #[cfg(feature = "editor-package-acacia-tweening")]
        if snapshot.inspector_target_type == "asset"
            && self
                .timeline_panel
                .as_ref()
                .is_some_and(|view| view.is_tween && view.asset_id == snapshot.inspector_target_id)
        {
            snapshot
                .inspector_fields
                .extend(self.tween_preview_fields.iter().cloned());
            if let Some(section) = snapshot
                .inspector_sections
                .iter_mut()
                .find(|section| section.title == "Tween")
            {
                section.fields.extend(self.tween_preview_fields);
            }
        }
        #[cfg(any(
            feature = "editor-package-acacia-timeline",
            feature = "editor-package-acacia-tweening"
        ))]
        {
            snapshot.timeline_panel = self.timeline_panel;
        }
        #[cfg(feature = "editor-package-acacia-animation3d")]
        {
            snapshot.animation_panel = self.animation_panel;
            snapshot.clip_source = self.clip_source;
            snapshot.skeleton_inspection = self.skeleton_inspection;
            snapshot.inspector_skeleton_inspection = self.inspector_skeleton_inspection;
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

#[cfg(any(
    feature = "editor-package-acacia-timeline",
    feature = "editor-package-acacia-tweening"
))]
fn selected_timeline_panel(session: &EditorSession) -> Option<TimelinePanelView> {
    #[cfg(feature = "editor-package-acacia-tweening")]
    if let Some(tween) = crate::project::selected_tween_view(&session.workspace.state) {
        return Some(tween);
    }
    #[cfg(feature = "editor-package-acacia-timeline")]
    return crate::project::selected_timeline_view(&session.workspace.state);
    #[cfg(not(feature = "editor-package-acacia-timeline"))]
    None
}
