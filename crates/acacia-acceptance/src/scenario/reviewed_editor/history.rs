use acacia_editor::session::{EditorCommandResult, EditorCommandStatus, EditorRefreshHint};

use crate::ScenarioScope;

use super::{
    fixture::CAMERA_ID,
    projection::{
        SessionProjection, capture_session, initial_projection, qualify_plain_success,
        qualify_project_root, renamed_projection, undone_rename_projection,
    },
};

const HISTORY_HINTS: &[EditorRefreshHint] = &[
    EditorRefreshHint::World,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

#[derive(Debug)]
pub(super) struct HistoryState {
    setup: Vec<String>,
    initial: Result<SessionProjection, String>,
    rename: EditorCommandResult,
    edited: Result<SessionProjection, String>,
    result: Option<HistoryResult>,
}

#[derive(Debug)]
struct HistoryResult {
    undo: EditorCommandResult,
    undone: Result<SessionProjection, String>,
    redo: EditorCommandResult,
    redone: Result<SessionProjection, String>,
}

impl HistoryState {
    pub(super) fn prepare(scope: &ScenarioScope) -> Result<Self, String> {
        let adapter = scope.editor_session()?;
        adapter.validate_import_worker()?;
        let root = adapter.installation().filesystem_root().to_owned();
        let mut session = adapter.session_mut()?;
        let setup = qualify_project_root(&session, &root)
            .err()
            .into_iter()
            .collect();
        let initial = capture_session(&session);
        let rename = session.rename_node(CAMERA_ID, "History Camera");
        let edited = capture_session(&session);
        Ok(Self {
            setup,
            initial,
            rename,
            edited,
            result: None,
        })
    }

    pub(super) fn execute(&mut self, scope: &ScenarioScope) -> Result<(), String> {
        if self.result.is_some() {
            return Err("reviewed editor history When executed more than once".to_owned());
        }
        let adapter = scope.editor_session()?;
        let mut session = adapter.session_mut()?;
        let undo = session.undo();
        let undone = capture_session(&session);
        let redo = session.redo();
        let redone = capture_session(&session);
        self.result = Some(HistoryResult {
            undo,
            undone,
            redo,
            redone,
        });
        Ok(())
    }

    pub(super) fn qualify_trace(&self) -> Result<(), String> {
        if !self.setup.is_empty() {
            return Err(self.setup.join("; "));
        }
        expect_projection(&self.initial, &initial_projection(), "initial")?;
        qualify_plain_success(&self.rename, "inspector", HISTORY_HINTS)?;
        let expected_edited = renamed_projection("History Camera");
        expect_projection(&self.edited, &expected_edited, "renamed")?;
        let result = self
            .result
            .as_ref()
            .ok_or_else(|| "reviewed editor history Then ran before When".to_owned())?;
        qualify_history_success(&result.undo, "undo")?;
        expect_projection(
            &result.undone,
            &undone_rename_projection(),
            "projection after undo",
        )?;
        qualify_history_success(&result.redo, "redo")?;
        expect_projection(&result.redone, &expected_edited, "projection after redo")
    }

    pub(super) fn qualify_identity(&self) -> Result<(), String> {
        let result = self
            .result
            .as_ref()
            .ok_or_else(|| "reviewed editor history Then ran before When".to_owned())?;
        let undo = result
            .undo
            .history_replay
            .as_deref()
            .ok_or_else(|| "undo returned no replayed transaction".to_owned())?;
        let redo = result
            .redo
            .history_replay
            .as_deref()
            .ok_or_else(|| "redo returned no replayed transaction".to_owned())?;
        if undo.transaction_id.as_uuid().is_nil() {
            return Err("undo returned the nil transaction identity".to_owned());
        }
        if undo.transaction_id != redo.transaction_id {
            return Err(format!(
                "undo transaction {:?} differs from redo transaction {:?}",
                undo.transaction_id, redo.transaction_id
            ));
        }
        Ok(())
    }
}

fn qualify_history_success(result: &EditorCommandResult, action: &str) -> Result<(), String> {
    if result.status != EditorCommandStatus::Succeeded
        || result.source != "history"
        || result.error_kind.is_some()
        || result.refresh_hints != HISTORY_HINTS
    {
        return Err(format!("{action} result mismatch: {result:?}"));
    }
    let replay = result
        .history_replay
        .as_deref()
        .ok_or_else(|| format!("{action} returned no history replay"))?;
    if replay.label != "Rename node Camera"
        || !replay.affected_asset_ids.is_empty()
        || !replay.affected_paths.is_empty()
    {
        return Err(format!("{action} replay mismatch: {replay:?}"));
    }
    Ok(())
}

fn expect_projection(
    observed: &Result<SessionProjection, String>,
    expected: &SessionProjection,
    label: &str,
) -> Result<(), String> {
    match observed {
        Ok(observed) if observed == expected => Ok(()),
        Ok(observed) => Err(format!(
            "{label} editor projection {observed:?} differs from {expected:?}"
        )),
        Err(error) => Err(format!("capture {label} editor projection: {error}")),
    }
}
