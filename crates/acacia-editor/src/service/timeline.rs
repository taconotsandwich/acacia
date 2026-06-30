use super::{project, EditorCommandResult, EditorProjectError, EditorRefreshHint, EditorService};

impl EditorService {
    /// Create an empty animation-clip asset for inspection in the Timeline window.
    /// Returns the command result plus the new path.
    pub fn create_animation_clip(
        &mut self,
        name: &str,
        duration: f32,
        sample_rate: f32,
    ) -> (EditorCommandResult, Option<String>) {
        match project::create_animation_clip_asset(&mut self.state, name, duration, sample_rate) {
            Ok(path) => (
                EditorCommandResult::succeeded(
                    format!("Created animation clip {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(path),
            ),
            Err(err) => (
                self.report_project_error("Create animation clip failed", "assets", err),
                None,
            ),
        }
    }

    /// Create an empty timeline asset (the timeline editor's "New Timeline").
    /// Returns the command result plus the new path.
    pub fn create_timeline(
        &mut self,
        name: &str,
        duration: f32,
    ) -> (EditorCommandResult, Option<String>) {
        match project::create_timeline_asset(&mut self.state, name, duration) {
            Ok(path) => (
                EditorCommandResult::succeeded(
                    format!("Created timeline {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(path),
            ),
            Err(err) => (
                self.report_project_error("Create timeline failed", "assets", err),
                None,
            ),
        }
    }

    /// Sample the selected timeline at scrub time `time` (seconds) into the
    /// transform edits its tracks drive at that instant. Read-only: it drives the
    /// edit-time scrub preview without mutating authoring state or the asset file
    /// (M4). Returns an empty vector when the selection is not a timeline.
    #[cfg(feature = "editor-package-acacia-timeline")]
    pub fn sample_selected_timeline(&self, time: f32) -> Vec<crate::state::TimelineSampleEdit> {
        project::sample_selected_timeline(&self.state, time)
    }

    /// Build the scrubbed scene the viewport previews at time `time`: the current
    /// authoring scene with the selected timeline's sampled transforms folded in.
    /// Read-only (it serializes a fresh [`acacia_node::NodeFile`] and overlays the
    /// sample) so the editor's authoritative scene is never touched; releasing the
    /// scrub re-reflects the untouched authoring scene. When the selection is not a
    /// timeline (or the timeline drives nothing at `time`) this is just the
    /// authoring scene, so the preview is a no-op. (M4)
    #[cfg(feature = "editor-package-acacia-timeline")]
    pub fn preview_timeline_scene(
        &self,
        time: f32,
    ) -> Result<acacia_node::NodeFile, crate::state::EditorStateError> {
        let mut scene = self.to_node_file()?;
        let edits = project::sample_selected_timeline(&self.state, time);
        project::apply_timeline_sample(&mut scene, &edits);
        Ok(scene)
    }

    /// Journal a timeline structural edit (track/clip/marker mutation), repaint
    /// the selection-driven surfaces, and report success/no-effect/failure. The
    /// rewrite is pushed to the asset journal so it undoes/redoes in lockstep
    /// with the engine command history, exactly like a material/duration edit.
    fn commit_timeline_edit(
        &mut self,
        outcome: Result<project::AssetFilesystemOperation, EditorProjectError>,
        error_prefix: &str,
    ) -> EditorCommandResult {
        match outcome {
            Ok(operation) => {
                let label = operation.label.clone();
                let refresh_hints = vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.asset_journal.push(operation);
                    EditorCommandResult::succeeded(format!("{label}."), "timeline", refresh_hints)
                } else {
                    EditorCommandResult::no_op(
                        format!("{label} had no effect."),
                        "timeline",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error(error_prefix, "timeline", err),
        }
    }

    /// Journal an animation clip timing edit and repaint every surface that can
    /// show the clip or a bound instance using it.
    fn commit_animation_edit(
        &mut self,
        outcome: Result<project::AssetFilesystemOperation, EditorProjectError>,
        error_prefix: &str,
    ) -> EditorCommandResult {
        match outcome {
            Ok(operation) => {
                let label = operation.label.clone();
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.asset_journal.push(operation);
                    EditorCommandResult::succeeded(format!("{label}."), "animation", refresh_hints)
                } else {
                    EditorCommandResult::no_op(
                        format!("{label} had no effect."),
                        "animation",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error(error_prefix, "animation", err),
        }
    }

    pub fn animation_clip2d_set_sample_rate(
        &mut self,
        asset_id: &str,
        sample_rate: &str,
    ) -> EditorCommandResult {
        let outcome =
            project::animation_clip2d_set_sample_rate(&mut self.state, asset_id, sample_rate);
        self.commit_animation_edit(outcome, "Set animation sample rate failed")
    }

    pub fn animation_clip3d_set_sample_rate(
        &mut self,
        asset_id: &str,
        sample_rate: &str,
    ) -> EditorCommandResult {
        let outcome =
            project::animation_clip3d_set_sample_rate(&mut self.state, asset_id, sample_rate);
        self.commit_animation_edit(outcome, "Set animation sample rate failed")
    }

    pub fn animation_clip2d_set_key_duration(
        &mut self,
        asset_id: &str,
        key_index: usize,
        duration: &str,
    ) -> EditorCommandResult {
        let outcome = project::animation_clip2d_set_key_duration(
            &mut self.state,
            asset_id,
            key_index,
            duration,
        );
        self.commit_animation_edit(outcome, "Set animation key duration failed")
    }

    /// Append a new track lane to the timeline asset.
    pub fn timeline_add_track(
        &mut self,
        asset_id: &str,
        name: &str,
        type_name: &str,
    ) -> EditorCommandResult {
        let outcome = project::timeline_add_track(&mut self.state, asset_id, name, type_name)
            .map(|(op, _)| op);
        self.commit_timeline_edit(outcome, "Add timeline track failed")
    }

    /// Remove a track lane (and its clips) from the timeline asset.
    pub fn timeline_remove_track(&mut self, asset_id: &str, track_id: &str) -> EditorCommandResult {
        let outcome = project::timeline_remove_track(&mut self.state, asset_id, track_id);
        self.commit_timeline_edit(outcome, "Remove timeline track failed")
    }

    /// Append a clip to a track lane.
    pub fn timeline_add_clip(
        &mut self,
        asset_id: &str,
        track_id: &str,
        start: f64,
        duration: f64,
    ) -> EditorCommandResult {
        let outcome =
            project::timeline_add_clip(&mut self.state, asset_id, track_id, start, duration)
                .map(|(op, _)| op);
        self.commit_timeline_edit(outcome, "Add timeline clip failed")
    }

    /// Remove a clip from a track lane.
    pub fn timeline_remove_clip(
        &mut self,
        asset_id: &str,
        track_id: &str,
        clip_id: &str,
    ) -> EditorCommandResult {
        let outcome = project::timeline_remove_clip(&mut self.state, asset_id, track_id, clip_id);
        self.commit_timeline_edit(outcome, "Remove timeline clip failed")
    }

    /// Move a clip along its lane (drag the clip body): set a new start.
    pub fn timeline_move_clip(
        &mut self,
        asset_id: &str,
        track_id: &str,
        clip_id: &str,
        new_start: f64,
    ) -> EditorCommandResult {
        let outcome =
            project::timeline_move_clip(&mut self.state, asset_id, track_id, clip_id, new_start);
        self.commit_timeline_edit(outcome, "Move timeline clip failed")
    }

    /// Trim a clip (drag an edge): set a new start and duration.
    pub fn timeline_trim_clip(
        &mut self,
        asset_id: &str,
        track_id: &str,
        clip_id: &str,
        new_start: f64,
        new_duration: f64,
    ) -> EditorCommandResult {
        let outcome = project::timeline_trim_clip(
            &mut self.state,
            asset_id,
            track_id,
            clip_id,
            new_start,
            new_duration,
        );
        self.commit_timeline_edit(outcome, "Trim timeline clip failed")
    }

    /// Add a marker to the timeline.
    pub fn timeline_add_marker(
        &mut self,
        asset_id: &str,
        name: &str,
        time: f64,
    ) -> EditorCommandResult {
        let outcome =
            project::timeline_add_marker(&mut self.state, asset_id, name, time).map(|(op, _)| op);
        self.commit_timeline_edit(outcome, "Add timeline marker failed")
    }

    /// Remove a marker from the timeline.
    pub fn timeline_remove_marker(
        &mut self,
        asset_id: &str,
        marker_id: &str,
    ) -> EditorCommandResult {
        let outcome = project::timeline_remove_marker(&mut self.state, asset_id, marker_id);
        self.commit_timeline_edit(outcome, "Remove timeline marker failed")
    }
}
