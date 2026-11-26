use acacia_animation3d::{AnimationClip3D, LoopMode, Skeleton};
use acacia_core::{Asset, AssetId};

use crate::clip_preview::{
    ClipPreviewFacts, ClipPreviewFrame, ClipPreviewPlayer, ClipPreviewSnapshot,
};
use crate::presentation::clip_preview::selected_clip_bone;
use crate::presentation::skeleton::selected_bone;
use crate::project;
use acacia_editor::session::{
    EditorSession, PreviewDisposition, PreviewEvent, PreviewHooks, PreviewSubject,
};
use acacia_editor::state::{AnimationPanelView, EditorPanelSnapshot};

/// An open clip: its runtime player, and the frame the clock last asked for.
/// The clock moves only when told to, so nothing plays behind the panel.
#[derive(Debug)]
struct ClipPreview {
    asset_id: String,
    clip_id: AssetId,
    skeleton_choice: Option<AssetId>,
    player: Result<ClipPreviewPlayer, String>,
    facts: ClipPreviewFacts,
    frame: ClipPreviewFrame,
    panel: Option<AnimationPanelView>,
    cursor: f32,
    playing: bool,
    revision: u64,
    notices: Vec<String>,
}

impl ClipPreview {
    fn open(
        session: &EditorSession,
        asset_id: String,
        clip_id: AssetId,
        skeleton_choice: Option<AssetId>,
    ) -> Self {
        let empty = "The clip has not been read.";
        let mut preview = Self {
            asset_id,
            clip_id,
            skeleton_choice,
            player: Err(empty.to_string()),
            facts: ClipPreviewFacts::unreadable(empty),
            frame: ClipPreviewFrame::unreadable(empty),
            panel: None,
            cursor: 0.0,
            playing: false,
            revision: 0,
            notices: Vec::new(),
        };
        preview.reload(session);
        preview
    }

    /// Read the clip and its skeleton again. A failed read stays open and says
    /// why, so a later reimport can bring it back.
    fn reload(&mut self, session: &EditorSession) {
        let state = session.editor_state();
        self.notices.clear();
        if let Some(choice) = self.skeleton_choice {
            let id = choice.to_string();
            if !state.assets().iter().any(|asset| asset.id == id) {
                self.skeleton_choice = None;
                self.notices.push(format!(
                    "Preview skeleton {id} left the project. The clip's own skeleton is back in use."
                ));
            }
        }
        let read = session
            .project_import_service()
            .map_err(|error| error.to_string())
            .and_then(|service| {
                project::read_clip_preview(
                    state,
                    service.target(),
                    self.clip_id,
                    self.skeleton_choice,
                )
            });
        self.player = read;
        self.facts = match &self.player {
            Ok(player) => player.facts(),
            Err(error) => ClipPreviewFacts::unreadable(error),
        };
        let asset = state
            .assets()
            .iter()
            .find(|asset| asset.id == self.asset_id);
        self.panel = match (&self.player, asset) {
            (Ok(player), Some(asset)) => Some(project::imported_clip_view(asset, player)),
            _ => None,
        };
        self.seek(self.cursor);
    }

    fn seek(&mut self, cursor: f32) {
        self.cursor = cursor;
        self.frame = match &mut self.player {
            Ok(player) => player.sample(cursor),
            Err(error) => ClipPreviewFrame::unreadable(error),
        };
        self.revision += 1;
    }

    /// Run the clock on. Returns where the playhead now shows, or `None` if
    /// the clip is not playing.
    fn advance(&mut self, seconds: f32) -> Option<f32> {
        if !self.playing {
            return None;
        }
        let clip = self.player.as_ref().ok()?.clip();
        let (duration, once) = (clip.duration, clip.loop_mode == LoopMode::Once);
        let cursor = self.cursor + seconds;
        if once && cursor >= duration {
            self.playing = false;
            self.seek(duration);
        } else {
            self.seek(cursor);
        }
        Some(self.frame.time)
    }

    fn play(&mut self) {
        let Ok(player) = &self.player else {
            return;
        };
        let clip = player.clip();
        if clip.duration <= 0.0 {
            return;
        }
        if clip.loop_mode == LoopMode::Once && self.cursor >= clip.duration {
            self.seek(0.0);
        }
        self.playing = true;
    }

    fn snapshot(&self) -> ClipPreviewSnapshot {
        ClipPreviewSnapshot {
            asset_id: self.asset_id.clone(),
            playing: self.playing,
            revision: self.revision,
            facts: self.facts.clone(),
            frame: self.frame.clone(),
            notices: self.notices.clone(),
        }
    }

    /// Keep the selected bone on the same joint after the skeleton it indexed
    /// changed. It moves with its path, and clears if that path is gone.
    fn rebind_selected_bone(&mut self, session: &mut EditorSession, before: &ClipPreviewFacts) {
        let selection = &session.presentation().structure_selection;
        let (Ok(before), Ok(after)) = (&before.skeleton, &self.facts.skeleton) else {
            return;
        };
        if selection.asset_id != self.asset_id {
            return;
        }
        let Some(bone) = selected_bone(&selection.element_id, before) else {
            return;
        };
        let path = &before.bones[bone].path;
        match after.bones.iter().find(|bone| bone.path == *path) {
            Some(bone) => {
                let element = format!("bone:{}", bone.index);
                session
                    .presentation_mut()
                    .select_structure(&self.asset_id, &element);
            }
            None => {
                session.presentation_mut().structure_selection = Default::default();
                self.notices.push(format!(
                    "Bone {} is gone from this skeleton, so its selection was cleared.",
                    path.join(" / ")
                ));
            }
        }
    }
}

/// A clip preview shows one asset and owns no world, so it survives what
/// replaces that asset and ends with anything else.
impl PreviewHooks for ClipPreview {
    fn on_event(&mut self, event: PreviewEvent, session: &mut EditorSession) -> PreviewDisposition {
        if event != PreviewEvent::AssetReplaced {
            return PreviewDisposition::TearDown;
        }
        let assets = session.assets();
        if !assets.iter().any(|asset| asset.id == self.asset_id) {
            return PreviewDisposition::TearDown;
        }
        let before = self.facts.clone();
        self.playing = false;
        self.reload(session);
        self.rebind_selected_bone(session, &before);
        PreviewDisposition::Keep
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        let preview = self.snapshot();
        if snapshot.animation_panel.is_none() && snapshot.selected_asset_id == self.asset_id {
            let bone = selected_clip_bone(snapshot, &preview);
            snapshot.animation_panel = self
                .panel
                .as_ref()
                .map(|panel| project::focused_clip_view(panel, bone));
        }
        snapshot.extensions.insert(preview);
    }

    fn watched_assets(&self) -> Vec<AssetId> {
        self.facts.skeleton_id.into_iter().collect()
    }
}

/// The preview of the selected imported 3D clip on its skeleton.
pub trait ClipPreviewing {
    /// Open a preview of the selected clip, and end one whose clip is no longer
    /// selected. Nothing opens during Play, which closed any preview and owns
    /// the runtime until it stops.
    fn sync_clip_preview(&mut self);

    fn play_clip_preview(&mut self);

    fn pause_clip_preview(&mut self);

    fn stop_clip_preview(&mut self);

    /// Run the preview's clock `seconds` further.
    fn advance_clip_preview(&mut self, seconds: f32);

    /// Preview against the next skeleton in the project, then the clip's own
    /// again. A clip may name none, and a runtime sampler refuses a skeleton it
    /// was not authored for, which this shows as it would at runtime.
    fn cycle_clip_preview_skeleton(&mut self);
}

impl ClipPreviewing for EditorSession {
    fn sync_clip_preview(&mut self) {
        let wanted = self
            .editor_state()
            .selected_asset()
            .filter(|asset| asset.kind == AnimationClip3D::TYPE_NAME)
            .filter(|_| !self.play_session_state().is_active())
            .and_then(|asset| Some((asset.id.clone(), asset.id.parse::<AssetId>().ok()?)));
        if let Some((owner, preview)) = self.preview::<ClipPreview>() {
            if wanted
                .as_ref()
                .is_some_and(|(id, _)| *id == preview.asset_id)
            {
                return;
            }
            self.close_preview(owner);
        }
        let Some((asset_id, clip_id)) = wanted else {
            return;
        };
        let preview = ClipPreview::open(self, asset_id, clip_id, None);
        self.open_preview(
            "animation-clip",
            PreviewSubject::Asset(clip_id),
            Box::new(preview),
        );
        let playhead = self.snapshot().animation_selection.playhead;
        seek_clip_preview(self, playhead);
    }

    fn play_clip_preview(&mut self) {
        if let Some((_, preview)) = self.preview_mut::<ClipPreview>() {
            preview.play();
        }
        show_clip_preview_time(self);
    }

    fn pause_clip_preview(&mut self) {
        if let Some((_, preview)) = self.preview_mut::<ClipPreview>() {
            preview.playing = false;
        }
    }

    fn stop_clip_preview(&mut self) {
        seek_clip_preview(self, 0.0);
        show_clip_preview_time(self);
    }

    fn advance_clip_preview(&mut self, seconds: f32) {
        let advanced = self
            .preview_mut::<ClipPreview>()
            .and_then(|(_, preview)| preview.advance(seconds));
        if let Some(time) = advanced {
            self.animation_view().seek(time);
        }
    }

    fn cycle_clip_preview_skeleton(&mut self) {
        let Some((owner, preview)) = self.preview::<ClipPreview>() else {
            return;
        };
        let skeletons: Vec<AssetId> = self
            .assets()
            .iter()
            .filter(|asset| asset.kind == Skeleton::TYPE_NAME)
            .filter_map(|asset| asset.id.parse().ok())
            .collect();
        let next = match preview.skeleton_choice {
            None => skeletons.first().copied(),
            Some(choice) => skeletons
                .iter()
                .position(|id| *id == choice)
                .and_then(|index| skeletons.get(index + 1).copied()),
        };
        let (asset_id, clip_id, cursor, before) = (
            preview.asset_id.clone(),
            preview.clip_id,
            preview.cursor,
            preview.facts.clone(),
        );
        self.close_preview(owner);
        let mut preview = ClipPreview::open(self, asset_id, clip_id, next);
        preview.seek(cursor);
        preview.rebind_selected_bone(self, &before);
        self.open_preview(
            "animation-clip",
            PreviewSubject::Asset(clip_id),
            Box::new(preview),
        );
    }
}

/// Scrubbing takes the clock's place: it stops playback and reports the
/// pose at `time`. Tags are read, never fired.
pub(super) fn seek_clip_preview(session: &mut EditorSession, time: f32) {
    if let Some((_, preview)) = session.preview_mut::<ClipPreview>() {
        preview.playing = false;
        preview.seek(time);
    }
}

fn show_clip_preview_time(session: &mut EditorSession) {
    if let Some((_, preview)) = session.preview::<ClipPreview>() {
        session.animation_view().seek(preview.frame.time);
    }
}
