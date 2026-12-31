use super::{AnimationEditing, commit_animation_edit};
use crate::project;
use acacia_editor::project::{CurveKeyEdit, EditorProjectError};
use acacia_editor::session::{EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_editor::state::ClipSourceAction;

const INTERPOLATIONS: [&str; 3] = ["Step", "Linear", "CubicSpline"];

/// Where the selected key sits: its clip, its curve, and its place in that curve.
struct KeyPlace {
    asset_id: String,
    curve_path: String,
    lane: usize,
    local: usize,
    interpolation: String,
}

/// Key edits of the selected 3D clip, and the clip's editable copy.
pub trait AnimationKeys {
    fn edit_animation_key_time(&mut self, stamp: &str, value: &str) -> EditorCommandResult;

    fn edit_animation_key_value(&mut self, stamp: &str, value: &str) -> EditorCommandResult;

    /// A new key on the selected key's lane at the playhead, holding the value
    /// of the key before it.
    fn add_animation_key_at_playhead(&mut self) -> EditorCommandResult;

    fn remove_animation_key(&mut self) -> EditorCommandResult;

    /// Move the selected key's curve on to the next interpolation mode. Curves
    /// have no tangents at runtime, so this is all of a curve's shape beyond its
    /// keys.
    fn cycle_animation_key_interpolation(&mut self) -> EditorCommandResult;

    /// See `project::animation::imported` for the policy this serves.
    fn make_editable_clip_copy(&mut self) -> EditorCommandResult;

    fn refresh_clip_from_source(&mut self) -> EditorCommandResult;
}

impl AnimationKeys for EditorSession {
    fn edit_animation_key_time(&mut self, stamp: &str, value: &str) -> EditorCommandResult {
        let Some(place) = animation_key_place(self, Some(stamp)) else {
            return super::animation_edit_rejected();
        };
        let Ok(time) = value.trim().parse::<f64>() else {
            return report_invalid_animation_key(self, format!("'{value}' is not a time."));
        };
        let edit = CurveKeyEdit::Move {
            index: place.local,
            time,
        };
        commit_animation_key_edit(self, &place, edit)
    }

    fn edit_animation_key_value(&mut self, stamp: &str, value: &str) -> EditorCommandResult {
        let Some(place) = animation_key_place(self, Some(stamp)) else {
            return super::animation_edit_rejected();
        };
        let edit = CurveKeyEdit::SetValue {
            index: place.local,
            value: value.to_owned(),
        };
        commit_animation_key_edit(self, &place, edit)
    }

    fn add_animation_key_at_playhead(&mut self) -> EditorCommandResult {
        let Some(place) = animation_key_place(self, None) else {
            return super::animation_edit_rejected();
        };
        let time = f64::from(self.snapshot().animation_selection.playhead);
        let edit = CurveKeyEdit::Add {
            time,
            value: String::new(),
        };
        commit_animation_key_edit(self, &place, edit)
    }

    fn remove_animation_key(&mut self) -> EditorCommandResult {
        let Some(place) = animation_key_place(self, None) else {
            return super::animation_edit_rejected();
        };
        let edit = CurveKeyEdit::Remove { index: place.local };
        commit_animation_key_edit(self, &place, edit)
    }

    fn cycle_animation_key_interpolation(&mut self) -> EditorCommandResult {
        let Some(place) = animation_key_place(self, None) else {
            return super::animation_edit_rejected();
        };
        let at = INTERPOLATIONS
            .iter()
            .position(|mode| *mode == place.interpolation)
            .unwrap_or(1);
        let next = INTERPOLATIONS[(at + 1) % INTERPOLATIONS.len()];
        commit_animation_key_edit(self, &place, CurveKeyEdit::Interpolation(next.to_owned()))
    }

    fn make_editable_clip_copy(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let offered = snapshot
            .clip_source
            .as_ref()
            .is_some_and(|source| source.action == ClipSourceAction::MakeEditableCopy);
        if !offered {
            return super::animation_edit_rejected();
        }
        let asset_id = snapshot.selected_asset_id.clone();
        self.in_operation_scope("Make editable copy", |session| {
            let outcome = session
                .edit_context()
                .project(|service, state| project::make_editable_clip_copy(service, state, &asset_id));
            match outcome {
                Ok((operation, copy)) => {
                    session.edit_context().record(operation);
                    session.set_asset_browser_folder("animations");
                    session.select_asset(&copy.to_string());
                    EditorCommandResult::succeeded(
                        "Made an editable copy of the clip.",
                        "animation",
                        vec![
                            EditorRefreshHint::Assets,
                            EditorRefreshHint::Console,
                            EditorRefreshHint::History,
                        ],
                    )
                }
                Err(error) => session
                    .edit_context()
                    .report("Make editable copy failed", "animation", error),
            }
        })
    }

    fn refresh_clip_from_source(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let offered = snapshot
            .clip_source
            .as_ref()
            .is_some_and(|source| source.action == ClipSourceAction::RefreshFromSource);
        if !offered {
            return super::animation_edit_rejected();
        }
        let asset_id = snapshot.selected_asset_id.clone();
        let outcome = self
            .edit_context()
            .project(|service, state| project::refresh_clip_from_source(service, state, &asset_id));
        commit_animation_edit(self, outcome, "Refresh from source failed")
    }
}

fn animation_key_place(session: &EditorSession, stamp: Option<&str>) -> Option<KeyPlace> {
    let snapshot = session.snapshot();
    let selection = &snapshot.animation_selection;
    if !selection.keys_editable || stamp.is_some_and(|stamp| stamp != selection.duration_stamp) {
        return None;
    }
    let key = selection.selected.as_ref()?;
    let view = snapshot.animation_panel.as_ref()?;
    let lane = view.lanes.get(key.lane_index)?;
    let (curve_path, _) = key.source.split_once(".keyframes[")?;
    Some(KeyPlace {
        asset_id: view.asset_id.clone(),
        curve_path: curve_path.to_owned(),
        lane: key.lane_index,
        local: lane.keys.iter().position(|other| other.source == key.source)?,
        interpolation: selection.interpolation.clone(),
    })
}

/// Apply `edit` to the curve at `place`, and keep the key it leaves selected.
fn commit_animation_key_edit(session: &mut EditorSession, place: &KeyPlace, edit: CurveKeyEdit) -> EditorCommandResult {
    let outcome = session.edit_context().project(|service, state| {
        project::animation_clip3d_edit_key(service, state, &place.asset_id, &place.curve_path, &edit)
    });
    let (outcome, selected) = match outcome {
        Ok((operation, selected)) => (Ok(operation), Some(selected)),
        Err(error) => (Err(error), None),
    };
    let result = commit_animation_edit(session, outcome, "Edit animation key failed");
    if let (Some(selected), false) = (selected, matches!(edit, CurveKeyEdit::Interpolation(_))) {
        let before: usize = session
            .snapshot()
            .animation_panel
            .iter()
            .flat_map(|view| view.lanes.iter().take(place.lane))
            .map(|lane| lane.keys.len())
            .sum();
        session.select_animation_key(before + selected);
    }
    result
}

fn report_invalid_animation_key(session: &mut EditorSession, message: String) -> EditorCommandResult {
    session.edit_context().report(
        "Edit animation key failed",
        "animation",
        EditorProjectError::InvalidAnimationClipEdit(message),
    )
}
