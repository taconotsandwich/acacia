use crate::{
    motion_database_authoring::{MotionDatabase, MotionDatabaseEditorSnapshot, MotionDatabaseSubject},
    presentation::motion_database::{candidate_label, issue, preview_status, query_status, stamp, status},
};
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::UIDocumentInstanceId;
use acacia_ui_script::{UICollectionRow, UICollectionRows, UIEvent, UIPresentationCommands};

use acacia_editor_ui::presentation::{flag, text};

use super::{
    DraftFieldAction, DraftFieldTracker, asset_path_label, is_editable_acaciadata_selected, run_preview_action,
};

mod commands;
mod references;
pub(super) use references::reference_field;

const COLLECTIONS: [&str; 4] = [
    "motion-database-bones",
    "motion-database-trajectory",
    "motion-database-clips",
    "motion-database-candidates",
];

#[derive(Clone, Default)]
pub(super) struct MotionDatabasePanel {
    fields: DraftFieldTracker,
}

impl MotionDatabasePanel {
    pub(super) fn cancel(&mut self) {
        self.fields.cancel();
    }

    pub(super) fn publish(
        &mut self,
        commands: &mut UIPresentationCommands,
        document: UIDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        collections: &mut UICollectionRows,
    ) {
        let view = snapshot.extensions.get::<MotionDatabaseEditorSnapshot>();
        self.fields.set_stamp(view.map(stamp).unwrap_or_default());
        let selected = is_editable_acaciadata_selected::<MotionDatabase>(snapshot);
        for (key, value) in [
            ("motion-database-open", view.is_some()),
            ("motion-database-closed", view.is_none()),
            ("motion-database-selected", selected),
            (
                "motion-database-apply",
                view.is_some_and(|view| view.dirty && view.diagnostics.is_empty()),
            ),
            ("motion-database-undo", view.is_some_and(|view| view.can_undo)),
            ("motion-database-redo", view.is_some_and(|view| view.can_redo)),
        ] {
            flag(commands, document, key, value);
        }
        text(commands, document, "motion-database-create-name", self.fields.name());
        let Some(view) = view else {
            for key in COLLECTIONS {
                collections.publish(commands, document, key, Vec::new());
            }
            return;
        };
        text(
            commands,
            document,
            "motion-database-name",
            &view.source_path.display().to_string(),
        );
        text(
            commands,
            document,
            "motion-database-status",
            &status(view, &snapshot.diagnostics),
        );
        text(
            commands,
            document,
            "motion-database-skeleton",
            &asset_path_label(snapshot, view.source.skeleton),
        );
        for (key, subject) in [
            ("skeleton", MotionDatabaseSubject::Skeleton),
            ("config", MotionDatabaseSubject::Config),
        ] {
            let problem = issue(view, subject);
            let has_issue = format!("motion-database-has-{key}-issue");
            flag(commands, document, &has_issue, !problem.is_empty());
            text(commands, document, &format!("motion-database-{key}-issue"), &problem);
        }
        for (key, value) in fields(view) {
            let value = self.fields.shown(key, value);
            text(commands, document, key, &value);
        }
        self.publish_rows(commands, document, snapshot, view, collections);
        self.publish_preview(commands, document, snapshot, view, collections);
    }

    fn publish_rows(
        &self,
        commands: &mut UIPresentationCommands,
        document: UIDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        view: &MotionDatabaseEditorSnapshot,
        collections: &mut UICollectionRows,
    ) {
        let row = |index: usize, subject| {
            let problem = issue(view, subject);
            UICollectionRow::new(index.to_string())
                .flag("has-issue", !problem.is_empty())
                .text("issue", problem)
        };
        collections.publish(
            commands,
            document,
            "motion-database-bones",
            view.source
                .config
                .pose_bones
                .iter()
                .enumerate()
                .map(|(index, bone)| row(index, MotionDatabaseSubject::PoseBone(index)).text("name", bone.clone()))
                .collect(),
        );
        collections.publish(
            commands,
            document,
            "motion-database-trajectory",
            view.source
                .config
                .trajectory_times
                .iter()
                .enumerate()
                .map(|(index, time)| {
                    let key = index.to_string();
                    UICollectionRow::new(key.clone()).text(
                        "time",
                        self.fields
                            .shown(&format!("motion-database-trajectory-time#{key}"), time.to_string()),
                    )
                })
                .collect(),
        );
        collections.publish(
            commands,
            document,
            "motion-database-clips",
            view.source
                .clips
                .iter()
                .enumerate()
                .map(|(index, clip)| {
                    row(index, MotionDatabaseSubject::Clip(index))
                        .text("clip", asset_path_label(snapshot, clip.clip_id))
                        .text(
                            "map",
                            clip.retarget.map_or_else(
                                || "No retarget map".to_owned(),
                                |retarget| format!("Retarget: {}", asset_path_label(snapshot, retarget.map)),
                            ),
                        )
                })
                .collect(),
        );
    }

    fn publish_preview(
        &self,
        commands: &mut UIPresentationCommands,
        document: UIDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        view: &MotionDatabaseEditorSnapshot,
        collections: &mut UICollectionRows,
    ) {
        let preview = view.preview.as_ref();
        let time = self.fields.shown(
            "motion-database-time",
            preview.map_or(0.0, |preview| preview.time).to_string(),
        );
        text(commands, document, "motion-database-time", &time);
        text(
            commands,
            document,
            "motion-database-preview-status",
            &match preview {
                Ok(preview) => preview_status(preview),
                Err(error) => error.clone(),
            },
        );
        let preview = preview.ok();
        text(
            commands,
            document,
            "motion-database-playback",
            &preview
                .and_then(|preview| preview.playback.as_ref())
                .map_or_else(String::new, |playback| {
                    format!(
                        "Playing {} at {:.3} s.",
                        asset_path_label(snapshot, playback.clip_id),
                        playback.cursor
                    )
                }),
        );
        let query = preview.and_then(|preview| preview.query.as_ref());
        text(
            commands,
            document,
            "motion-database-query",
            &query.map_or_else(|| "No search has run yet.".to_owned(), query_status),
        );
        collections.publish(
            commands,
            document,
            "motion-database-candidates",
            query.map_or_else(Vec::new, |query| {
                query
                    .candidates
                    .iter()
                    .enumerate()
                    .map(|(index, candidate)| {
                        let clip = asset_path_label(snapshot, candidate.clip_id);
                        UICollectionRow::new(index.to_string()).text("label", candidate_label(candidate, &clip))
                    })
                    .collect()
            }),
        );
    }

    pub(super) fn handle(
        &mut self,
        event: &UIEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        let id = event.authored_id();
        if !id.starts_with("motion-database-") {
            return None;
        }
        if id == "motion-database-create-name" {
            return self.fields.handle_create_name(event);
        }
        let row = acacia_editor_ui::ui_event::item_text_key(event).map(str::to_owned);
        let field = row.as_ref().map_or_else(|| id.to_owned(), |row| format!("{id}#{row}"));
        let (value, expected) = match self.fields.handle_field_event(event, &field, false)? {
            DraftFieldAction::Pending => return Some(Ok(())),
            DraftFieldAction::Commit { value, expected } => (value, expected),
        };
        let id = id.to_owned();
        let name = self.fields.name().to_owned();
        run_preview_action(session, "motion-database", true, move |session| {
            commands::command(session, &expected, &id, row.as_deref(), &value, &name)
        })
    }
}

/// What each lone field of the panel holds in the draft and the search.
fn fields(view: &MotionDatabaseEditorSnapshot) -> [(&'static str, String); 15] {
    let config = &view.source.config;
    let search = &view.settings;
    [
        ("motion-database-sample-rate", config.sample_rate.to_string()),
        (
            "motion-database-weight-pose-positions",
            config.weights.pose_positions.to_string(),
        ),
        (
            "motion-database-weight-pose-velocities",
            config.weights.pose_velocities.to_string(),
        ),
        (
            "motion-database-weight-trajectory-positions",
            config.weights.trajectory_positions.to_string(),
        ),
        (
            "motion-database-weight-trajectory-facings",
            config.weights.trajectory_facings.to_string(),
        ),
        ("motion-database-search-pose-weight", search.pose_weight.to_string()),
        (
            "motion-database-search-trajectory-weight",
            search.trajectory_weight.to_string(),
        ),
        ("motion-database-search-query-rate", search.query_rate.to_string()),
        ("motion-database-search-threshold", search.change_threshold.to_string()),
        (
            "motion-database-search-inertialize",
            search.inertialize_duration.to_string(),
        ),
        (
            "motion-database-search-half-life",
            search.steering_half_life.to_string(),
        ),
        (
            "motion-database-search-velocity-x",
            search.desired_velocity[0].to_string(),
        ),
        (
            "motion-database-search-velocity-z",
            search.desired_velocity[1].to_string(),
        ),
        ("motion-database-search-facing-x", search.desired_facing[0].to_string()),
        ("motion-database-search-facing-z", search.desired_facing[1].to_string()),
    ]
}
