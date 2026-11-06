use acacia_asset::hash_bytes;
use acacia_editor::session::{EditorCommandResult, EditorRefreshHint};

use crate::{ScenarioScope, scenario::read_bounded_regular_file};

use super::{
    fixture::{CAMERA_ID, EXPECTED_SAVED_WORLD, WORLD_PATH},
    projection::{
        SessionProjection, capture_session, initial_projection, qualify_plain_success,
        qualify_project_root, renamed_projection, reopened_saved_projection, saved_projection,
    },
};

const MAX_WORLD_BYTES: u64 = 1024 * 1024;
const WORLD_EDIT_HINTS: &[EditorRefreshHint] = &[
    EditorRefreshHint::World,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

#[derive(Debug)]
pub(super) struct SaveState {
    root: std::path::PathBuf,
    setup: Vec<String>,
    initial: Result<SessionProjection, String>,
    initial_bytes: Result<Vec<u8>, String>,
    rename: EditorCommandResult,
    renamed: Result<SessionProjection, String>,
    result: Option<SaveResult>,
}

#[derive(Debug)]
struct SaveResult {
    save: EditorCommandResult,
    saved: Result<SessionProjection, String>,
    saved_bytes: Result<Vec<u8>, String>,
    reopen_error: Option<String>,
    reopened_root: Result<(), String>,
    reopened: Result<SessionProjection, String>,
    reopened_bytes: Result<Vec<u8>, String>,
}

impl SaveState {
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
        let initial_bytes = read_world(&root);
        let rename = session.rename_node(CAMERA_ID, "Main Camera");
        let renamed = capture_session(&session);
        Ok(Self {
            root,
            setup,
            initial,
            initial_bytes,
            rename,
            renamed,
            result: None,
        })
    }

    pub(super) fn execute(&mut self, scope: &ScenarioScope) -> Result<(), String> {
        if self.result.is_some() {
            return Err("reviewed editor save When executed more than once".to_owned());
        }
        let adapter = scope.editor_session()?;
        let save = {
            let mut session = adapter.session_mut()?;
            session.save_world()
        };
        let saved = {
            let session = adapter.session()?;
            capture_session(&session)
        };
        let saved_bytes = read_world(&self.root);
        let reopen_error = adapter.reopen().err();
        let (reopened_root, reopened) = if reopen_error.is_none() {
            let session = adapter.session()?;
            (
                qualify_project_root(&session, &self.root),
                capture_session(&session),
            )
        } else {
            (
                Err("editor session did not reopen".to_owned()),
                Err("editor session did not reopen".to_owned()),
            )
        };
        let reopened_bytes = read_world(&self.root);
        self.result = Some(SaveResult {
            save,
            saved,
            saved_bytes,
            reopen_error,
            reopened_root,
            reopened,
            reopened_bytes,
        });
        Ok(())
    }

    pub(super) fn qualify_saved_bytes(&self) -> Result<(), String> {
        self.qualify_setup_and_rename()?;
        let initial_bytes = self
            .initial_bytes
            .as_ref()
            .map_err(|error| format!("read initial editor world: {error}"))?;
        if initial_bytes == EXPECTED_SAVED_WORLD.as_bytes() {
            return Err("initial fixture already equals the reviewed saved bytes".to_owned());
        }
        let result = self.result()?;
        qualify_plain_success(
            &result.save,
            "project",
            &[EditorRefreshHint::World, EditorRefreshHint::Console],
        )?;
        expect_projection(&result.saved, &saved_projection(), "saved")?;
        let saved = result
            .saved_bytes
            .as_ref()
            .map_err(|error| format!("read saved editor world: {error}"))?;
        if saved != EXPECTED_SAVED_WORLD.as_bytes() {
            return Err(format!(
                "saved world digest {} differs from reviewed canonical digest {}",
                hash_bytes(saved),
                hash_bytes(EXPECTED_SAVED_WORLD.as_bytes())
            ));
        }
        let reopened = result
            .reopened_bytes
            .as_ref()
            .map_err(|error| format!("read reopened editor world: {error}"))?;
        if reopened != saved {
            return Err(format!(
                "reopen changed saved world digest {} to {}",
                hash_bytes(saved),
                hash_bytes(reopened)
            ));
        }
        Ok(())
    }

    pub(super) fn qualify_reopened_projection(&self) -> Result<(), String> {
        self.qualify_setup_and_rename()?;
        let result = self.result()?;
        if let Some(error) = &result.reopen_error {
            return Err(format!("reopen editor project: {error}"));
        }
        result
            .reopened_root
            .as_ref()
            .map_err(|error| error.clone())?;
        expect_projection(&result.reopened, &reopened_saved_projection(), "reopened")
    }

    pub(super) fn qualify_reopened_clean(&self) -> Result<(), String> {
        let result = self.result()?;
        let reopened = result
            .reopened
            .as_ref()
            .map_err(|error| format!("capture reopened dirty state: {error}"))?;
        let dirty = reopened.dirty;
        if dirty.world
            || dirty.asset_registry
            || dirty.project_settings
            || dirty.scripts
            || dirty.project
        {
            return Err(format!(
                "reopened editor dirty state is not clear: {dirty:?}"
            ));
        }
        Ok(())
    }

    fn qualify_setup_and_rename(&self) -> Result<(), String> {
        if !self.setup.is_empty() {
            return Err(self.setup.join("; "));
        }
        expect_projection(&self.initial, &initial_projection(), "initial")?;
        qualify_plain_success(&self.rename, "inspector", WORLD_EDIT_HINTS)?;
        expect_projection(
            &self.renamed,
            &renamed_projection("Main Camera"),
            "dirty renamed",
        )
    }

    fn result(&self) -> Result<&SaveResult, String> {
        self.result
            .as_ref()
            .ok_or_else(|| "reviewed editor save Then ran before When".to_owned())
    }
}

fn read_world(root: &std::path::Path) -> Result<Vec<u8>, String> {
    read_bounded_regular_file(
        &root.join(WORLD_PATH),
        MAX_WORLD_BYTES,
        "reviewed editor world",
    )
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
