//! The sprite clip preview's place in the session: the preview lifecycle, and the
//! commands the Animation panel plays it with. What plays is the player the panel's
//! presentation owns.

use acacia_core::AssetId;
use acacia_core::playback::PlaybackOwner;

use crate::presentation::sprite_preview::{FollowingPlayer, Player};
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorSession, PreviewDisposition, PreviewEvent,
    PreviewHooks, PreviewSubject,
};
use acacia_editor::state::EditorPanelSnapshot;

const SPRITE_CLIP_KIND: &str = "acacia.animation2d.spriteanimationclip";

#[derive(Debug)]
pub(super) struct SpriteClipPreview {
    asset_id: String,
    pub(super) player: FollowingPlayer,
}

impl PreviewHooks for SpriteClipPreview {
    fn on_event(
        &mut self,
        event: PreviewEvent,
        _session: &mut EditorSession,
    ) -> PreviewDisposition {
        match event {
            PreviewEvent::ProjectSwitched
            | PreviewEvent::PlayEntered
            | PreviewEvent::PlayExited => PreviewDisposition::TearDown,
            // A replaced asset is followed when it is next projected, and one that
            // is gone stops being wanted the next time the panel syncs.
            PreviewEvent::AssetReplaced | PreviewEvent::DocumentClosed => PreviewDisposition::Keep,
        }
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        snapshot.animation_preview = snapshot
            .animation_panel
            .as_ref()
            .filter(|panel| panel.asset_id == self.asset_id)
            .map(|panel| self.player.project(&self.asset_id, panel));
    }
}

/// The playing preview of the selected sprite clip.
pub trait SpritePreviewing {
    /// Make the preview match the panel: stopped while it does not show, playing
    /// the sprite clip it shows while it does. Play ended any preview when it began
    /// and none opens while it runs: the panel asks again when it stops.
    fn sync_animation_preview(&mut self, showing: bool);

    fn play_animation_preview(&mut self);

    fn pause_animation_preview(&mut self);

    fn restart_animation_preview(&mut self);

    /// Set how fast the preview plays. It belongs to the preview, not the clip, so
    /// it is not saved and takes no history.
    fn set_animation_preview_speed(&mut self, stamp: &str, value: &str) -> EditorCommandResult;

    /// Tick the preview by `seconds`. Returns whether what the panels show changed,
    /// which most ticks do not: a frame lasts longer than one.
    fn advance_animation_preview(&mut self, seconds: f32) -> bool;
}

impl SpritePreviewing for EditorSession {
    fn sync_animation_preview(&mut self, showing: bool) {
        if !showing {
            if let Some((_, preview)) = self.preview_mut::<SpriteClipPreview>() {
                preview.player.get_mut().pause();
            }
            return;
        }
        if self.play_session_state().is_active() {
            return;
        }
        let snapshot = self.snapshot();
        // A view with no lanes reports a clip it could not read.
        let wanted = snapshot
            .animation_panel
            .as_ref()
            .filter(|view| view.clip_kind == SPRITE_CLIP_KIND && !view.lanes.is_empty());
        let open = self
            .preview::<SpriteClipPreview>()
            .map(|(id, preview)| (id, preview.asset_id.clone()));
        let same = open.as_ref().map(|(_, asset)| asset.as_str())
            == wanted.map(|view| view.asset_id.as_str());
        if !same {
            if let Some((id, _)) = open {
                self.close_preview(id);
            }
            if let Some((view, asset)) =
                wanted.and_then(|view| Some((view, view.asset_id.parse::<AssetId>().ok()?)))
            {
                let owner = self.open_preview(
                    "animation",
                    PreviewSubject::Asset(asset),
                    Box::new(SpriteClipPreview {
                        asset_id: view.asset_id.clone(),
                        player: FollowingPlayer::new(asset, view),
                    }),
                );
                if let Some((_, preview)) = self.preview_mut::<SpriteClipPreview>() {
                    let owner = PlaybackOwner::from_raw(owner.raw());
                    preview.player.get_mut().begin(owner);
                }
            }
        }
        let holding = self
            .preview::<SpriteClipPreview>()
            .is_some_and(|(_, preview)| !preview.player.is_playing());
        if holding {
            hold_animation_preview_at(self, snapshot.animation_selection.playhead);
        }
    }

    fn play_animation_preview(&mut self) {
        step_animation_preview(self, Player::play);
    }

    fn pause_animation_preview(&mut self) {
        if let Some((_, preview)) = self.preview_mut::<SpriteClipPreview>() {
            preview.player.get_mut().pause();
        }
    }

    fn restart_animation_preview(&mut self) {
        step_animation_preview(self, Player::restart);
    }

    fn set_animation_preview_speed(&mut self, stamp: &str, value: &str) -> EditorCommandResult {
        let speed = value
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|speed| speed.is_finite() && *speed > 0.0);
        let Some(speed) = speed else {
            return EditorCommandResult::failed(
                "Preview speed must be a finite, positive number.",
                "animation",
                EditorCommandErrorKind::Validation,
                Vec::new(),
            );
        };
        if self.snapshot().animation_selection.context != stamp {
            return super::animation_edit_rejected();
        }
        let Some((_, preview)) = self.preview_mut::<SpriteClipPreview>() else {
            return super::animation_edit_rejected();
        };
        preview.player.get_mut().set_speed(speed);
        EditorCommandResult::succeeded(format!("Preview speed {speed}."), "animation", Vec::new())
    }

    fn advance_animation_preview(&mut self, seconds: f32) -> bool {
        let mut changed = false;
        step_animation_preview(self, |player| changed = player.advance(seconds));
        changed
    }
}

/// Stop the preview on what the panel's playhead points at.
pub(super) fn hold_animation_preview_at(session: &mut EditorSession, position: f32) {
    if let Some((_, preview)) = session.preview_mut::<SpriteClipPreview>() {
        preview.player.get_mut().hold_at(position);
    }
}

fn step_animation_preview(session: &mut EditorSession, step: impl FnOnce(&mut Player)) {
    let Some((_, preview)) = session.preview_mut::<SpriteClipPreview>() else {
        return;
    };
    let player = preview.player.get_mut();
    step(player);
    if let Some(playhead) = player.playhead() {
        session.animation_view().seek(playhead);
    }
}

#[cfg(test)]
#[path = "../tests/session/sprite_preview.rs"]
mod tests;
