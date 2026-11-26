use std::collections::BTreeMap;

use crate::{
    motion_database_authoring::{
        MotionDatabase, MotionDatabaseEditorSnapshot, MotionDatabaseSubject,
    },
    presentation::motion_database::{
        candidate_label, issue, preview_status, query_status, stamp, status,
    },
};
use acacia_core::{Asset, AssetId};
use acacia_editor::{
    session::{
        EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorRefreshHint,
        EditorSession,
    },
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiDocumentInstanceId, UiEventId, UiEventPhase};

use acacia_editor_ui::presentation::{flag, text};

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
    stamp: String,
    /// What each field holds while it is being typed in, and the draft it was
    /// typed against. A field in a row is named `id#row`.
    drafts: BTreeMap<String, (String, String)>,
    name: String,
}

impl MotionDatabasePanel {
    pub(super) fn cancel(&mut self) {
        self.drafts.clear();
    }

    pub(super) fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        collections: &mut UiCollectionRows,
    ) {
        let view = snapshot.extensions.get::<MotionDatabaseEditorSnapshot>();
        self.stamp = view.map(stamp).unwrap_or_default();
        let selected = snapshot.assets.iter().any(|asset| {
            asset.id == snapshot.selected_asset_id
                && asset.kind == MotionDatabase::TYPE_NAME
                && !asset.path.contains('#')
                && asset.path.ends_with(".acaciadata")
        });
        for (key, value) in [
            ("motion-database-open", view.is_some()),
            ("motion-database-closed", view.is_none()),
            ("motion-database-selected", selected),
            (
                "motion-database-apply",
                view.is_some_and(|view| view.dirty && view.diagnostics.is_empty()),
            ),
            (
                "motion-database-undo",
                view.is_some_and(|view| view.can_undo),
            ),
            (
                "motion-database-redo",
                view.is_some_and(|view| view.can_redo),
            ),
        ] {
            flag(commands, document, key, value);
        }
        text(
            commands,
            document,
            "motion-database-create-name",
            &self.name,
        );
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
            &asset_label(snapshot, view.source.skeleton),
        );
        for (key, subject) in [
            ("skeleton", MotionDatabaseSubject::Skeleton),
            ("config", MotionDatabaseSubject::Config),
        ] {
            let problem = issue(view, subject);
            let has_issue = format!("motion-database-has-{key}-issue");
            flag(commands, document, &has_issue, !problem.is_empty());
            text(
                commands,
                document,
                &format!("motion-database-{key}-issue"),
                &problem,
            );
        }
        for (key, value) in fields(view) {
            let value = self.shown(key, value);
            text(commands, document, key, &value);
        }
        self.publish_rows(commands, document, snapshot, view, collections);
        self.publish_preview(commands, document, snapshot, view, collections);
    }

    fn publish_rows(
        &self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        view: &MotionDatabaseEditorSnapshot,
        collections: &mut UiCollectionRows,
    ) {
        let row = |index: usize, subject| {
            let problem = issue(view, subject);
            UiCollectionRow::new(index.to_string())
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
                .map(|(index, bone)| {
                    row(index, MotionDatabaseSubject::PoseBone(index)).text("name", bone.clone())
                })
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
                    UiCollectionRow::new(key.clone()).text(
                        "time",
                        self.shown(
                            &format!("motion-database-trajectory-time#{key}"),
                            time.to_string(),
                        ),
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
                        .text("clip", asset_label(snapshot, clip.clip_id))
                        .text(
                            "map",
                            clip.retarget.map_or_else(
                                || "No retarget map".to_owned(),
                                |retarget| {
                                    format!("Retarget: {}", asset_label(snapshot, retarget.map))
                                },
                            ),
                        )
                })
                .collect(),
        );
    }

    fn publish_preview(
        &self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        view: &MotionDatabaseEditorSnapshot,
        collections: &mut UiCollectionRows,
    ) {
        let preview = view.preview.as_ref();
        let time = self.shown(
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
                        asset_label(snapshot, playback.clip_id),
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
                        let clip = asset_label(snapshot, candidate.clip_id);
                        UiCollectionRow::new(index.to_string())
                            .text("label", candidate_label(candidate, &clip))
                    })
                    .collect()
            }),
        );
    }

    fn shown(&self, key: &str, value: String) -> String {
        self.drafts.get(key).map_or(value, |draft| draft.0.clone())
    }

    pub(super) fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let id = event.authored_id();
        if !id.starts_with("motion-database-") {
            return None;
        }
        if id == "motion-database-create-name" {
            if event.what() == (UiEventId::Change, UiEventPhase::End) {
                self.name = event.text()?.to_owned();
            }
            return Some(Ok(()));
        }
        let row = event.item_text_key().map(str::to_owned);
        let field = row
            .as_ref()
            .map_or_else(|| id.to_owned(), |row| format!("{id}#{row}"));
        // A field holds a draft from the first keystroke, so one only visited edits nothing.
        if event.what() == (UiEventId::Focus, UiEventPhase::Start) {
            return Some(Ok(()));
        }
        if event.what() == (UiEventId::Change, UiEventPhase::End) {
            if let Some(value) = event.text() {
                let draft = self
                    .drafts
                    .entry(field)
                    .or_insert_with(|| (String::new(), self.stamp.clone()));
                draft.0 = value.to_owned();
            }
            return Some(Ok(()));
        }
        if matches!(
            event.what(),
            (UiEventId::Submit, UiEventPhase::Cancel) | (UiEventId::Mount, UiEventPhase::End)
        ) {
            self.drafts.remove(&field);
            return Some(Ok(()));
        }
        let (value, expected) = if matches!(
            event.what(),
            (UiEventId::Submit, UiEventPhase::End) | (UiEventId::Focus, UiEventPhase::End)
        ) {
            self.drafts.remove(&field)?
        } else if event.what() == (UiEventId::Command, UiEventPhase::End) {
            (String::new(), self.stamp.clone())
        } else {
            return None;
        };
        let id = id.to_owned();
        let name = self.name.clone();
        run(session, move |session| {
            commands::command(session, &expected, &id, row.as_deref(), &value, &name)
        })
    }
}

/// What each lone field of the panel holds in the draft and the search.
fn fields(view: &MotionDatabaseEditorSnapshot) -> [(&'static str, String); 15] {
    let config = &view.source.config;
    let search = &view.settings;
    [
        (
            "motion-database-sample-rate",
            config.sample_rate.to_string(),
        ),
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
        (
            "motion-database-search-pose-weight",
            search.pose_weight.to_string(),
        ),
        (
            "motion-database-search-trajectory-weight",
            search.trajectory_weight.to_string(),
        ),
        (
            "motion-database-search-query-rate",
            search.query_rate.to_string(),
        ),
        (
            "motion-database-search-threshold",
            search.change_threshold.to_string(),
        ),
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
        (
            "motion-database-search-facing-x",
            search.desired_facing[0].to_string(),
        ),
        (
            "motion-database-search-facing-z",
            search.desired_facing[1].to_string(),
        ),
    ]
}

fn asset_label(snapshot: &EditorPanelSnapshot, id: AssetId) -> String {
    let id = id.to_string();
    snapshot
        .assets
        .iter()
        .find(|asset| asset.id == id)
        .map_or(id.clone(), |asset| asset.path.clone())
}

/// Runs a panel action and redraws the preview it may have changed.
fn run(
    session: &SessionHandle,
    action: impl FnOnce(&mut EditorSession) -> Result<EditorCommandResult, String> + Send + 'static,
) -> Option<Result<(), String>> {
    let result = session.command(move |session| match action(session) {
        Ok(result) => result,
        Err(message) => EditorCommandResult::failed(
            message,
            "motion-database",
            EditorCommandErrorKind::Validation,
            vec![EditorRefreshHint::Inspector],
        ),
    })?;
    session.with_services(|services| services.render().request_asset_preview(3));
    // An edit that changes nothing, as a field committing its value again does,
    // is not a failure to report.
    if result.status == EditorCommandStatus::NoOp {
        return Some(Ok(()));
    }
    Some(acacia_editor_ui::actions::result(result))
}
