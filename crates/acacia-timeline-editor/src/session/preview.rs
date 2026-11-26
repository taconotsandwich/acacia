//! The timeline's scrub preview, under the rules every animation preview keeps
//! (a montage's and a 3D clip's too):
//!
//! - One owner, through the session's preview hooks.
//! - Time is in seconds, clamped to the subject's length.
//! - It never writes the source.
//! - Its time survives an edit or a reimport of the subject, and the pose is
//!   evaluated again at that time.
//! - It ends when its document closes, its project switches, its subject is
//!   removed, it is stopped, or the panel leaves its subject.
//! - Letting go of the ruler leaves the time and the pose until it is stopped.
//!
//! Play takes the world, so a preview that shows on it, as this one does, ends
//! when Play starts. A 3D clip's also closes, and opens again when Play stops
//! because it follows the selection. A montage's keeps its draft through Play.
//! A 3D clip's stop rewinds it: that preview ends when the panel leaves its
//! clip.

use acacia_core::AssetId;

use acacia_editor::presentation::timeline::TimelineSelection;
use acacia_editor::session::{
    EditorSession, PreviewDisposition, PreviewEvent, PreviewHooks, PreviewSubject,
};
use acacia_editor::state::{EditorPanelSnapshot, TimelinePreviewSnapshot};

#[derive(Debug)]
struct TimelinePreview {
    asset_id: String,
    time: f32,
}

impl PreviewHooks for TimelinePreview {
    fn on_event(&mut self, event: PreviewEvent, session: &mut EditorSession) -> PreviewDisposition {
        let assets = session.assets();
        if event == PreviewEvent::AssetReplaced
            && assets.iter().any(|asset| asset.id == self.asset_id)
        {
            PreviewDisposition::Keep
        } else {
            PreviewDisposition::TearDown
        }
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        snapshot.timeline_preview = Some(TimelinePreviewSnapshot {
            asset_id: self.asset_id.clone(),
            time: self.time,
        });
    }
}

/// The Timeline panel's ruler: the scrub preview it opens on the scene.
pub trait TimelineScrub {
    /// Move the playhead, and show the selected timeline at it. Nothing opens
    /// during Play, which owns the world until it stops.
    fn scrub_timeline(&mut self, time: f32) -> TimelineSelection;

    /// End the preview. The source was never touched, so the scene the viewport
    /// goes back to is the one it left.
    fn stop_timeline_preview(&mut self);

    /// The time the viewport should show, while a preview is open.
    fn timeline_preview_time(&self) -> Option<f32>;
}

impl TimelineScrub for EditorSession {
    fn scrub_timeline(&mut self, time: f32) -> TimelineSelection {
        let snapshot = self.snapshot();
        let selection = self.timeline_view().scrub(&snapshot, time);
        // A tween previews through its own bindings, not as a timeline.
        let shown = snapshot
            .timeline_panel
            .filter(|view| view.playback_enabled && !view.is_tween)
            .filter(|_| !self.play_session_state().is_active());
        if let Some(view) = shown {
            show_timeline_preview(self, view.asset_id, selection.playhead);
        }
        self.publish_snapshot();
        selection
    }

    fn stop_timeline_preview(&mut self) {
        if let Some((owner, _)) = self.preview::<TimelinePreview>() {
            self.close_preview(owner);
            self.publish_snapshot();
        }
    }

    fn timeline_preview_time(&self) -> Option<f32> {
        self.preview::<TimelinePreview>()
            .map(|(_, preview)| preview.time)
    }
}

fn show_timeline_preview(session: &mut EditorSession, asset_id: String, time: f32) {
    if let Some((owner, preview)) = session.preview_mut::<TimelinePreview>() {
        if preview.asset_id == asset_id {
            preview.time = time;
            return;
        }
        session.close_preview(owner);
    }
    let Ok(id) = asset_id.parse::<AssetId>() else {
        return;
    };
    session.open_preview(
        "timeline",
        PreviewSubject::Asset(id),
        Box::new(TimelinePreview { asset_id, time }),
    );
}
