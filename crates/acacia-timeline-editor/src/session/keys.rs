use acacia_editor::presentation::timeline::{TimelinePoint, TimelineSelection, editable_track};
use acacia_editor::project::CurveKeyEdit;
use acacia_editor::session::{EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_editor::state::{TimelineFieldView, TimelinePanelView};

use crate::project::{self, TimelineFieldTarget};

use super::TimelineEditing;
use super::interaction::{TimelineGestures, timeline_edit_rejected};

/// What a field row names, and the row's fields: `track.name`, `clip.start` or
/// `marker.time`.
fn field_target(selection: &TimelineSelection, scope: &str) -> Option<TimelineFieldTarget> {
    match scope {
        "track" if !selection.track.is_empty() => Some(TimelineFieldTarget::Track {
            track: selection.track.clone(),
        }),
        "clip" if !selection.clip.is_empty() => Some(TimelineFieldTarget::Clip {
            track: selection.track.clone(),
            clip: selection.clip.clone(),
        }),
        "marker" if !selection.marker.is_empty() => Some(TimelineFieldTarget::Marker {
            id: selection.marker.clone(),
        }),
        _ => None,
    }
}

fn target_fields<'a>(
    view: &'a TimelinePanelView,
    target: &TimelineFieldTarget,
) -> Option<&'a [TimelineFieldView]> {
    match target {
        TimelineFieldTarget::Track { track } => view
            .tracks
            .iter()
            .find(|row| row.id == *track)
            .map(|row| row.fields.as_slice()),
        TimelineFieldTarget::Clip { track, clip } => view
            .clips
            .iter()
            .find(|row| row.track_id == *track && row.id == *clip)
            .map(|row| row.fields.as_slice()),
        TimelineFieldTarget::Marker { id } => view
            .markers
            .iter()
            .find(|row| row.id == *id)
            .map(|row| row.fields.as_slice()),
    }
}

/// The Timeline panel's track, key and marker rows and their field edits.
pub trait TimelineKeys {
    /// A press on the selected clip's own track keeps the clip: only a press on
    /// another clip moves it within a track.
    fn select_timeline_track(&mut self, track: &str) -> TimelineSelection;

    fn select_timeline_key(&mut self, index: usize) -> TimelineSelection;

    fn select_timeline_marker(&mut self, marker: &str) -> TimelineSelection;

    /// Add a track of `type_name` to the selected timeline. A registered track
    /// becomes the selection: its clips are what the next `+ Clip` is for.
    fn timeline_add_track_of_type(&mut self, type_name: &str) -> EditorCommandResult;

    fn timeline_remove_selected_track(&mut self) -> EditorCommandResult;

    /// Key the selected clip where the playhead crosses it.
    /// A blank value copies the key before the playhead, or starts from a value
    /// of the kind the track declares. A curve whose track declares none has to
    /// be given its first value.
    fn timeline_add_key_at_playhead(&mut self, value: &str) -> EditorCommandResult;

    fn timeline_set_key_time(&mut self, index: usize, text: &str) -> EditorCommandResult;

    fn timeline_set_key_value(&mut self, index: usize, value: &str) -> EditorCommandResult;

    fn timeline_remove_key(&mut self, index: usize) -> EditorCommandResult;

    /// Set the field a row names. On a locked track, only its lock.
    fn timeline_edit_field(&mut self, row: &str, value: &str) -> EditorCommandResult;

    /// Set a field to the choice after the one it holds.
    fn timeline_cycle_field(&mut self, row: &str) -> EditorCommandResult;

    fn timeline_add_marker_at_playhead(&mut self) -> EditorCommandResult;

    fn timeline_remove_selected_marker(&mut self) -> EditorCommandResult;

    fn begin_timeline_point_drag(
        &mut self,
        point: TimelinePoint,
        anchor: f32,
        pixels_per_second: f32,
    ) -> TimelineSelection;

    fn update_timeline_point_drag(&mut self, pointer: f32) -> TimelineSelection;

    fn cancel_timeline_point_drag(&mut self) -> TimelineSelection;

    /// One journal step, whatever the drag passed through on its way.
    fn commit_timeline_point_drag(&mut self) -> EditorCommandResult;
}

impl TimelineKeys for EditorSession {
    fn select_timeline_track(&mut self, track: &str) -> TimelineSelection {
        let current = self.timeline_view().project(&self.snapshot());
        if current.track == track {
            return current;
        }
        self.select_timeline_clip(track, "")
    }

    fn select_timeline_key(&mut self, index: usize) -> TimelineSelection {
        let selection = self.timeline_view().select_key(&self.snapshot(), index);
        self.publish_snapshot();
        selection
    }

    fn select_timeline_marker(&mut self, marker: &str) -> TimelineSelection {
        let selection = self.timeline_view().select_marker(&self.snapshot(), marker);
        self.publish_snapshot();
        selection
    }

    fn timeline_add_track_of_type(&mut self, type_name: &str) -> EditorCommandResult {
        let type_name = type_name.trim();
        if type_name.is_empty() {
            return timeline_edit_rejected("Name a track type to add a track.");
        }
        let Some(view) = self.snapshot().timeline_panel.filter(|view| view.editable) else {
            return timeline_edit_rejected("Select an editable timeline to add a track.");
        };
        let result = self.timeline_add_track(
            &view.asset_id,
            &format!("Track {}", view.tracks.len() + 1),
            type_name,
        );
        if result.is_success() && project::timeline_track_is_registered(type_name) {
            let added = self
                .snapshot()
                .timeline_panel
                .and_then(|view| view.tracks.last().map(|track| track.id.clone()));
            if let Some(track) = added {
                self.select_timeline_clip(&track, "");
            }
        }
        result
    }

    fn timeline_remove_selected_track(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        if !snapshot.timeline_selection.can_remove_track {
            return timeline_edit_rejected("Select an unlocked timeline track to remove it.");
        }
        let Some(view) = snapshot.timeline_panel else {
            return timeline_edit_rejected("Select a timeline to remove a track.");
        };
        self.timeline_remove_track(&view.asset_id, &snapshot.timeline_selection.track)
    }

    fn timeline_add_key_at_playhead(&mut self, value: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let selection = &snapshot.timeline_selection;
        let clip = snapshot.timeline_panel.as_ref().and_then(|view| {
            view.clips
                .iter()
                .find(|clip| clip.track_id == selection.track && clip.id == selection.clip)
        });
        let Some(clip) = clip else {
            return timeline_edit_rejected("Select a clip to key it.");
        };
        let local = (f64::from(selection.playhead) - clip.start) * clip.speed;
        let time = local.clamp(0.0, clip.duration * clip.speed);
        timeline_key_edit(
            self,
            CurveKeyEdit::Add {
                time,
                value: value.to_owned(),
            },
            "Add timeline key failed",
        )
    }

    fn timeline_set_key_time(&mut self, index: usize, text: &str) -> EditorCommandResult {
        let Ok(time) = text.trim().parse::<f64>() else {
            return timeline_edit_rejected("A key time must be a number.");
        };
        timeline_key_edit(
            self,
            CurveKeyEdit::Move { index, time },
            "Move timeline key failed",
        )
    }

    fn timeline_set_key_value(&mut self, index: usize, value: &str) -> EditorCommandResult {
        timeline_key_edit(
            self,
            CurveKeyEdit::SetValue {
                index,
                value: value.to_string(),
            },
            "Edit timeline key failed",
        )
    }

    fn timeline_remove_key(&mut self, index: usize) -> EditorCommandResult {
        timeline_key_edit(
            self,
            CurveKeyEdit::Remove { index },
            "Remove timeline key failed",
        )
    }

    fn timeline_edit_field(&mut self, row: &str, value: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let selection = &snapshot.timeline_selection;
        let Some((scope, key)) = row.split_once('.') else {
            return timeline_edit_rejected("That is not a timeline field.");
        };
        let Some(target) = field_target(selection, scope) else {
            return timeline_edit_rejected("Select what that field belongs to.");
        };
        let Some(view) = snapshot
            .timeline_panel
            .as_ref()
            .filter(|view| view.editable)
        else {
            return timeline_edit_rejected("Select an editable timeline to edit it.");
        };
        if scope != "marker" && row != "track.locked" && !editable_track(view, &selection.track) {
            return timeline_edit_rejected("Unlock the track to edit it.");
        }
        let mut cx = self.edit_context();
        let outcome = cx.project(|service, state| {
            project::timeline_set_field(service, state, &view.asset_id, &target, key, value)
        });
        cx.commit(outcome, "timeline", "Edit timeline field failed")
    }

    fn timeline_cycle_field(&mut self, row: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let selection = &snapshot.timeline_selection;
        let field = row.split_once('.').and_then(|(scope, key)| {
            let view = snapshot.timeline_panel.as_ref()?;
            let target = field_target(selection, scope)?;
            target_fields(view, &target)?
                .iter()
                .find(|field| field.key == key)
                .cloned()
        });
        let Some(field) = field.filter(|field| !field.choices.is_empty()) else {
            return timeline_edit_rejected("That field has no choices.");
        };
        let next = field
            .choices
            .iter()
            .position(|choice| *choice == field.value)
            .map_or(0, |at| (at + 1) % field.choices.len());
        self.timeline_edit_field(row, &field.choices[next])
    }

    fn timeline_add_marker_at_playhead(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let Some(view) = snapshot.timeline_panel.filter(|view| view.editable) else {
            return timeline_edit_rejected("Select an editable timeline to add a marker.");
        };
        let time = f64::from(snapshot.timeline_selection.playhead);
        self.timeline_add_marker(&view.asset_id, "Signal", time)
    }

    fn timeline_remove_selected_marker(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let selection = &snapshot.timeline_selection;
        let Some(view) = snapshot
            .timeline_panel
            .as_ref()
            .filter(|view| view.editable)
        else {
            return timeline_edit_rejected("Select an editable timeline to remove a marker.");
        };
        if selection.marker.is_empty() {
            return timeline_edit_rejected("Select a marker to remove it.");
        }
        self.timeline_remove_marker(&view.asset_id, &selection.marker)
    }

    fn begin_timeline_point_drag(
        &mut self,
        point: TimelinePoint,
        anchor: f32,
        pixels_per_second: f32,
    ) -> TimelineSelection {
        let selection =
            self.timeline_view()
                .begin_point(&self.snapshot(), point, anchor, pixels_per_second);
        self.publish_snapshot();
        selection
    }

    fn update_timeline_point_drag(&mut self, pointer: f32) -> TimelineSelection {
        let selection = self.timeline_view().update_point(&self.snapshot(), pointer);
        self.publish_snapshot();
        selection
    }

    fn cancel_timeline_point_drag(&mut self) -> TimelineSelection {
        let selection = self.timeline_view().cancel_point(&self.snapshot());
        self.publish_snapshot();
        selection
    }

    fn commit_timeline_point_drag(&mut self) -> EditorCommandResult {
        let Some(edit) = self.timeline_view().finish_point(&self.snapshot()) else {
            return EditorCommandResult::no_op(
                String::new(),
                "timeline",
                vec![EditorRefreshHint::Inspector],
            );
        };
        match edit.point {
            TimelinePoint::Key { index, .. } => timeline_key_edit(
                self,
                CurveKeyEdit::Move {
                    index,
                    time: edit.time,
                },
                "Move timeline key failed",
            ),
            TimelinePoint::Marker { id } => {
                let target = TimelineFieldTarget::Marker { id };
                let mut cx = self.edit_context();
                let outcome = cx.project(|service, state| {
                    project::timeline_set_field(
                        service,
                        state,
                        &edit.asset,
                        &target,
                        "time",
                        &edit.time.to_string(),
                    )
                });
                cx.commit(outcome, "timeline", "Move timeline marker failed")
            }
        }
    }
}

/// Apply one key edit to the selected clip. The key the edit leaves selected
/// follows it through a change of order.
fn timeline_key_edit(
    session: &mut EditorSession,
    edit: CurveKeyEdit,
    prefix: &str,
) -> EditorCommandResult {
    let snapshot = session.snapshot();
    let selection = &snapshot.timeline_selection;
    let view = snapshot.timeline_panel.as_ref();
    let Some(view) = view.filter(|view| editable_track(view, &selection.track)) else {
        return timeline_edit_rejected("Select a clip on an unlocked track to edit its keys.");
    };
    if selection.clip.is_empty() {
        return timeline_edit_rejected("Select a clip to edit its keys.");
    }
    let mut selected = None;
    let mut cx = session.edit_context();
    let outcome = cx.project(|service, state| {
        let (operation, index) = project::timeline_edit_key(
            service,
            state,
            &view.asset_id,
            &selection.track,
            &selection.clip,
            &edit,
        )?;
        selected = Some(index);
        Ok(operation)
    });
    let result = cx.commit(outcome, "timeline", prefix);
    if let Some(index) = selected {
        session.select_timeline_key(index);
    }
    result
}
