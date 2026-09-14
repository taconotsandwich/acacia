use crate::presentation::timeline::TimelineSelection;
use crate::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession,
};
use acacia_ui_controls::TimeSpanDrag;

impl EditorSession {
    pub fn select_timeline_clip(&mut self, track: &str, clip: &str) -> TimelineSelection {
        let selection = self.timeline_view.select(&self.snapshot(), track, clip);
        self.publish_snapshot();
        selection
    }

    pub fn scrub_timeline(&mut self, time: f32) -> TimelineSelection {
        let selection = self.timeline_view.scrub(&self.snapshot(), time);
        self.publish_snapshot();
        selection
    }

    pub fn begin_timeline_drag(
        &mut self,
        track: &str,
        clip: &str,
        mode: TimeSpanDrag,
        anchor: f32,
        pixels_per_second: f32,
    ) -> TimelineSelection {
        let selection = self.timeline_view.begin_drag(
            &self.snapshot(),
            track,
            clip,
            mode,
            anchor,
            pixels_per_second,
        );
        self.publish_snapshot();
        selection
    }

    pub fn update_timeline_drag(&mut self, pointer: f32) -> TimelineSelection {
        let selection = self.timeline_view.update_drag(&self.snapshot(), pointer);
        self.publish_snapshot();
        selection
    }

    pub fn cancel_timeline_drag(&mut self) -> TimelineSelection {
        let selection = self.timeline_view.cancel_drag(&self.snapshot());
        self.publish_snapshot();
        selection
    }

    pub fn commit_timeline_drag(&mut self) -> EditorCommandResult {
        let Some(edit) = self.timeline_view.finish_drag(&self.snapshot()) else {
            return EditorCommandResult::no_op(
                String::new(),
                "timeline",
                vec![EditorRefreshHint::Inspector],
            );
        };
        match edit.mode {
            TimeSpanDrag::Move => {
                self.timeline_move_clip(&edit.asset, &edit.track, &edit.clip, edit.range.start)
            }
            TimeSpanDrag::TrimStart | TimeSpanDrag::TrimEnd => self.timeline_trim_clip(
                &edit.asset,
                &edit.track,
                &edit.clip,
                edit.range.start,
                edit.range.duration,
            ),
        }
    }

    pub fn timeline_add_default_track(&mut self) -> EditorCommandResult {
        let Some(view) = self.snapshot().timeline_panel.filter(|view| view.editable) else {
            return timeline_edit_rejected("Select an editable timeline to add a track.");
        };
        self.timeline_add_track(
            &view.asset_id,
            &format!("Track {}", view.tracks.len() + 1),
            "TransformPosition",
        )
    }

    pub fn timeline_append_clip(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        if !snapshot.timeline_selection.can_add_clip {
            return timeline_edit_rejected("Select an unlocked timeline track to add a clip.");
        }
        let Some(view) = snapshot.timeline_panel else {
            return timeline_edit_rejected("Select a timeline to add a clip.");
        };
        let track = snapshot.timeline_selection.track;
        let start = view
            .clips
            .iter()
            .filter(|clip| clip.track_id == track)
            .map(|clip| f64::from(clip.start) + f64::from(clip.duration))
            .fold(0.0_f64, f64::max);
        self.timeline_add_clip(&view.asset_id, &track, start, 1.0)
    }

    pub fn timeline_remove_selected_clip(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        if !snapshot.timeline_selection.can_remove_clip {
            return timeline_edit_rejected(
                "Select a clip on an unlocked timeline track to remove it.",
            );
        }
        let Some(view) = snapshot.timeline_panel else {
            return timeline_edit_rejected("Select a timeline to remove a clip.");
        };
        self.timeline_remove_clip(
            &view.asset_id,
            &snapshot.timeline_selection.track,
            &snapshot.timeline_selection.clip,
        )
    }
}

fn timeline_edit_rejected(message: &str) -> EditorCommandResult {
    EditorCommandResult::failed(
        message,
        "timeline",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Inspector],
    )
}
