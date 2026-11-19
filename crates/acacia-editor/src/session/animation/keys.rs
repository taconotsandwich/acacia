use super::{EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::project::{self, CurveKeyEdit};
use crate::state::ClipSourceAction;

const INTERPOLATIONS: [&str; 3] = ["Step", "Linear", "CubicSpline"];

/// Where the selected key sits: its clip, its curve, and its place in that curve.
struct KeyPlace {
    asset_id: String,
    curve_path: String,
    lane: usize,
    local: usize,
    interpolation: String,
}

impl EditorSession {
    fn animation_key_place(&self, stamp: Option<&str>) -> Option<KeyPlace> {
        let snapshot = self.snapshot();
        let selection = &snapshot.animation_selection;
        if !selection.keys_editable || stamp.is_some_and(|stamp| stamp != selection.duration_stamp)
        {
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
            local: lane
                .keys
                .iter()
                .position(|other| other.source == key.source)?,
            interpolation: selection.interpolation.clone(),
        })
    }

    /// Apply `edit` to the curve at `place`, and keep the key it leaves selected.
    fn commit_animation_key_edit(
        &mut self,
        place: &KeyPlace,
        edit: CurveKeyEdit,
    ) -> EditorCommandResult {
        let outcome = self.project_import_service().and_then(|service| {
            project::animation_clip3d_edit_key(
                &service,
                &mut self.workspace.state,
                &place.asset_id,
                &place.curve_path,
                &edit,
            )
        });
        let (outcome, selected) = match outcome {
            Ok((operation, selected)) => (Ok(operation), Some(selected)),
            Err(error) => (Err(error), None),
        };
        let result = self.commit_animation_edit(outcome, "Edit animation key failed");
        if let (Some(selected), false) = (selected, matches!(edit, CurveKeyEdit::Interpolation(_)))
        {
            let before: usize = self
                .snapshot()
                .animation_panel
                .iter()
                .flat_map(|view| view.lanes.iter().take(place.lane))
                .map(|lane| lane.keys.len())
                .sum();
            self.select_animation_key(before + selected);
        }
        result
    }

    pub fn edit_animation_key_time(&mut self, stamp: &str, value: &str) -> EditorCommandResult {
        let Some(place) = self.animation_key_place(Some(stamp)) else {
            return super::animation_edit_rejected();
        };
        let Ok(time) = value.trim().parse::<f64>() else {
            return self.report_invalid_animation_key(format!("'{value}' is not a time."));
        };
        let edit = CurveKeyEdit::Move {
            index: place.local,
            time,
        };
        self.commit_animation_key_edit(&place, edit)
    }

    pub fn edit_animation_key_value(&mut self, stamp: &str, value: &str) -> EditorCommandResult {
        let Some(place) = self.animation_key_place(Some(stamp)) else {
            return super::animation_edit_rejected();
        };
        let edit = CurveKeyEdit::SetValue {
            index: place.local,
            value: value.to_owned(),
        };
        self.commit_animation_key_edit(&place, edit)
    }

    /// A new key on the selected key's lane at the playhead, holding the value
    /// of the key before it.
    pub fn add_animation_key_at_playhead(&mut self) -> EditorCommandResult {
        let Some(place) = self.animation_key_place(None) else {
            return super::animation_edit_rejected();
        };
        let time = f64::from(self.snapshot().animation_selection.playhead);
        let edit = CurveKeyEdit::Add {
            time,
            value: String::new(),
        };
        self.commit_animation_key_edit(&place, edit)
    }

    pub fn remove_animation_key(&mut self) -> EditorCommandResult {
        let Some(place) = self.animation_key_place(None) else {
            return super::animation_edit_rejected();
        };
        let edit = CurveKeyEdit::Remove { index: place.local };
        self.commit_animation_key_edit(&place, edit)
    }

    /// Move the selected key's curve on to the next interpolation mode. Curves
    /// have no tangents at runtime, so this is all of a curve's shape beyond its
    /// keys.
    pub fn cycle_animation_key_interpolation(&mut self) -> EditorCommandResult {
        let Some(place) = self.animation_key_place(None) else {
            return super::animation_edit_rejected();
        };
        let at = INTERPOLATIONS
            .iter()
            .position(|mode| *mode == place.interpolation)
            .unwrap_or(1);
        let next = INTERPOLATIONS[(at + 1) % INTERPOLATIONS.len()];
        self.commit_animation_key_edit(&place, CurveKeyEdit::Interpolation(next.to_owned()))
    }

    /// See `project::animation::imported` for the policy this serves.
    pub fn make_editable_clip_copy(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let offered = snapshot
            .clip_source
            .as_ref()
            .is_some_and(|source| source.action == ClipSourceAction::MakeEditableCopy);
        if !offered {
            return super::animation_edit_rejected();
        }
        let asset_id = snapshot.selected_asset_id.clone();
        let outcome = self.project_import_service().and_then(|service| {
            project::make_editable_clip_copy(&service, &mut self.workspace.state, &asset_id)
        });
        match outcome {
            Ok(copy) => {
                self.set_asset_browser_folder("animations");
                self.select_asset(&copy.to_string());
                EditorCommandResult::succeeded(
                    "Made an editable copy of the clip.",
                    "animation",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                )
            }
            Err(error) => {
                self.report_project_error("Make editable copy failed", "animation", error)
            }
        }
    }

    pub fn refresh_clip_from_source(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let offered = snapshot
            .clip_source
            .as_ref()
            .is_some_and(|source| source.action == ClipSourceAction::RefreshFromSource);
        if !offered {
            return super::animation_edit_rejected();
        }
        let asset_id = snapshot.selected_asset_id.clone();
        let outcome = self.project_import_service().and_then(|service| {
            project::refresh_clip_from_source(&service, &mut self.workspace.state, &asset_id)
        });
        self.commit_animation_edit(outcome, "Refresh from source failed")
    }

    fn report_invalid_animation_key(&mut self, message: String) -> EditorCommandResult {
        self.report_project_error(
            "Edit animation key failed",
            "animation",
            project::EditorProjectError::InvalidAnimationClipEdit(message),
        )
    }
}
