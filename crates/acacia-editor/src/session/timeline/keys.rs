use crate::presentation::timeline::{TimelinePoint, TimelineSelection, editable_track};
use crate::project::{self, CurveKeyEdit, EditorProjectError, TimelineFieldTarget};
use crate::session::{EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::state::{TimelineFieldView, TimelinePanelView};

use super::interaction::timeline_edit_rejected;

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

impl EditorSession {
    /// A press on the selected clip's own track keeps the clip: only a press on
    /// another clip moves it within a track.
    pub fn select_timeline_track(&mut self, track: &str) -> TimelineSelection {
        let current = self.timeline_view.project(&self.snapshot());
        if current.track == track {
            return current;
        }
        self.select_timeline_clip(track, "")
    }

    pub fn select_timeline_key(&mut self, index: usize) -> TimelineSelection {
        let selection = self.timeline_view.select_key(&self.snapshot(), index);
        self.publish_snapshot();
        selection
    }

    pub fn select_timeline_marker(&mut self, marker: &str) -> TimelineSelection {
        let selection = self.timeline_view.select_marker(&self.snapshot(), marker);
        self.publish_snapshot();
        selection
    }

    /// Add a track of `type_name` to the selected timeline. A registered track
    /// becomes the selection: its clips are what the next `+ Clip` is for.
    pub fn timeline_add_track_of_type(&mut self, type_name: &str) -> EditorCommandResult {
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
        if result.is_success() && crate::project::timeline_track_is_registered(type_name) {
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

    pub fn timeline_remove_selected_track(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        if !snapshot.timeline_selection.can_remove_track {
            return timeline_edit_rejected("Select an unlocked timeline track to remove it.");
        }
        let Some(view) = snapshot.timeline_panel else {
            return timeline_edit_rejected("Select a timeline to remove a track.");
        };
        self.timeline_remove_track(&view.asset_id, &snapshot.timeline_selection.track)
    }

    /// Apply one key edit to the selected clip. The key the edit leaves selected
    /// follows it through a change of order.
    fn timeline_key_edit(&mut self, edit: CurveKeyEdit, prefix: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let selection = &snapshot.timeline_selection;
        let view = snapshot.timeline_panel.as_ref();
        let Some(view) = view.filter(|view| editable_track(view, &selection.track)) else {
            return timeline_edit_rejected("Select a clip on an unlocked track to edit its keys.");
        };
        if selection.clip.is_empty() {
            return timeline_edit_rejected("Select a clip to edit its keys.");
        }
        let mut selected = None;
        let outcome = self.project_import_service().and_then(|service| {
            let (operation, index) = project::timeline_edit_key(
                &service,
                &mut self.workspace.state,
                &view.asset_id,
                &selection.track,
                &selection.clip,
                &edit,
            )?;
            selected = Some(index);
            Ok(operation)
        });
        let result = self.commit_timeline_edit(outcome, prefix);
        if let Some(index) = selected {
            self.select_timeline_key(index);
        }
        result
    }

    /// Key the selected clip where the playhead crosses it.
    /// A blank value copies the key before the playhead, or starts from a value
    /// of the kind the track declares. A curve whose track declares none has to
    /// be given its first value.
    pub fn timeline_add_key_at_playhead(&mut self, value: &str) -> EditorCommandResult {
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
        self.timeline_key_edit(
            CurveKeyEdit::Add {
                time,
                value: value.to_owned(),
            },
            "Add timeline key failed",
        )
    }

    pub fn timeline_set_key_time(&mut self, index: usize, text: &str) -> EditorCommandResult {
        let Ok(time) = text.trim().parse::<f64>() else {
            return timeline_edit_rejected("A key time must be a number.");
        };
        self.timeline_key_edit(
            CurveKeyEdit::Move { index, time },
            "Move timeline key failed",
        )
    }

    pub fn timeline_set_key_value(&mut self, index: usize, value: &str) -> EditorCommandResult {
        self.timeline_key_edit(
            CurveKeyEdit::SetValue {
                index,
                value: value.to_string(),
            },
            "Edit timeline key failed",
        )
    }

    pub fn timeline_remove_key(&mut self, index: usize) -> EditorCommandResult {
        self.timeline_key_edit(CurveKeyEdit::Remove { index }, "Remove timeline key failed")
    }

    /// Set the field a row names. On a locked track, only its lock.
    pub fn timeline_edit_field(&mut self, row: &str, value: &str) -> EditorCommandResult {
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
        let outcome = self.project_import_service().and_then(|service| {
            project::timeline_set_field(
                &service,
                &mut self.workspace.state,
                &view.asset_id,
                &target,
                key,
                value,
            )
        });
        self.commit_timeline_edit(outcome, "Edit timeline field failed")
    }

    /// Set a field to the choice after the one it holds.
    pub fn timeline_cycle_field(&mut self, row: &str) -> EditorCommandResult {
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

    pub fn timeline_add_marker_at_playhead(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let Some(view) = snapshot.timeline_panel.filter(|view| view.editable) else {
            return timeline_edit_rejected("Select an editable timeline to add a marker.");
        };
        let time = f64::from(snapshot.timeline_selection.playhead);
        self.timeline_add_marker(&view.asset_id, "Signal", time)
    }

    pub fn timeline_remove_selected_marker(&mut self) -> EditorCommandResult {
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

    pub fn begin_timeline_point_drag(
        &mut self,
        point: TimelinePoint,
        anchor: f32,
        pixels_per_second: f32,
    ) -> TimelineSelection {
        let selection =
            self.timeline_view
                .begin_point(&self.snapshot(), point, anchor, pixels_per_second);
        self.publish_snapshot();
        selection
    }

    pub fn update_timeline_point_drag(&mut self, pointer: f32) -> TimelineSelection {
        let selection = self.timeline_view.update_point(&self.snapshot(), pointer);
        self.publish_snapshot();
        selection
    }

    pub fn cancel_timeline_point_drag(&mut self) -> TimelineSelection {
        let selection = self.timeline_view.cancel_point(&self.snapshot());
        self.publish_snapshot();
        selection
    }

    /// One journal step, whatever the drag passed through on its way.
    pub fn commit_timeline_point_drag(&mut self) -> EditorCommandResult {
        let Some(edit) = self.timeline_view.finish_point(&self.snapshot()) else {
            return EditorCommandResult::no_op(
                String::new(),
                "timeline",
                vec![EditorRefreshHint::Inspector],
            );
        };
        match edit.point {
            TimelinePoint::Key { index, .. } => self.timeline_key_edit(
                CurveKeyEdit::Move {
                    index,
                    time: edit.time,
                },
                "Move timeline key failed",
            ),
            TimelinePoint::Marker { id } => {
                let target = TimelineFieldTarget::Marker { id };
                let outcome: Result<_, EditorProjectError> =
                    self.project_import_service().and_then(|service| {
                        project::timeline_set_field(
                            &service,
                            &mut self.workspace.state,
                            &edit.asset,
                            &target,
                            "time",
                            &edit.time.to_string(),
                        )
                    });
                self.commit_timeline_edit(outcome, "Move timeline marker failed")
            }
        }
    }
}
