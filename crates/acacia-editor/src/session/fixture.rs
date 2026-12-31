//! A Play backend and a project to run it in, the session events a test
//! raises by hand and the proof that a create gesture is one undo step, for
//! tests here and in the package editors.

use std::path::PathBuf;

use acacia_core::AssetId;

use acacia_node::NodeFile;

use crate::play::{PlayError, PlayModeBackend, PlaySessionStart, PlayStepResult, PlayViewport};
use crate::session::{EditorCommandResult, EditorSession};

/// A Play backend whose enter or step can be told to fail.
#[derive(Debug, Default)]
pub struct FixtureBackend {
    pub active: bool,
    pub world: Option<NodeFile>,
    pub fail_enter: bool,
    pub fail_step: bool,
}

impl PlayModeBackend for FixtureBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let PlaySessionStart { world, .. } = start;
        if self.fail_enter {
            return Err(PlayError::backend("fixture enter failed"));
        }
        self.active = true;
        self.world = Some(world.clone());
        Ok(PlayStepResult {
            frame: 0,
            ..PlayStepResult::default()
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        if self.fail_step {
            self.active = false;
            return Err(PlayError::backend("fixture step failed"));
        }
        Ok(PlayStepResult {
            frame: u64::from(frames),
            ..PlayStepResult::default()
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.active = false;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.world.clone().ok_or(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

/// A new project with one world open and `backend` installed for Play.
pub fn play_session(backend: FixtureBackend) -> (tempfile::TempDir, EditorSession) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("play-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.new_world(Some("assets/worlds/play.acacia".to_string()));
    session.install_play_backend(backend).unwrap();
    (temp, session)
}

/// Run `create`, a gesture that makes an asset file, and prove it is one undo
/// step named for that file: undo takes the file and its asset away and puts
/// the selection back, and redo puts back the same bytes under the same asset
/// with the selection the gesture left. The asset is the new one the gesture
/// selects, else the one asset it adds.
pub fn assert_creation_is_one_undo_step(
    session: &mut EditorSession,
    create: impl FnOnce(&mut EditorSession) -> EditorCommandResult,
) {
    let before = session.snapshot();
    let created = create(session);
    assert!(created.is_success(), "{created:?}");
    let made = session.snapshot();
    let added: Vec<_> = made
        .assets
        .iter()
        .filter(|asset| before.assets.iter().all(|old| old.id != asset.id))
        .collect();
    let selected = added.iter().copied().find(|asset| asset.id == made.selected_asset_id);
    let asset = selected.unwrap_or_else(|| {
        let paths: Vec<_> = added.iter().map(|asset| asset.path.as_str()).collect();
        assert_eq!(paths.len(), 1, "the gesture adds one asset: {paths:?}");
        added[0]
    });
    let file = std::path::Path::new(&made.project_path).join(&asset.path);
    let bytes = std::fs::read(&file).unwrap();
    let name = file.file_name().unwrap().to_str().unwrap();
    let stem = name.split('.').next().unwrap();
    assert_eq!(made.undo_label, format!("Create {stem}"));

    let undone = session.undo();
    assert!(undone.is_success(), "{undone:?}");
    let after_undo = session.snapshot();
    assert!(!file.exists(), "undo takes {} away", asset.path);
    assert!(
        after_undo.assets.iter().all(|entry| entry.id != asset.id),
        "undo takes {} away",
        asset.id
    );
    assert_eq!(after_undo.selected_asset_id, before.selected_asset_id);
    assert_eq!(after_undo.undo_label, before.undo_label, "creating is one step");

    let redone = session.redo();
    assert!(redone.is_success(), "{redone:?}");
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    let after_redo = session.snapshot();
    assert!(
        after_redo
            .assets
            .iter()
            .any(|entry| entry.id == asset.id && entry.path == asset.path)
    );
    assert_eq!(after_redo.selected_asset_id, made.selected_asset_id);
}

impl EditorSession {
    /// Re-read the open project's enabled packages, as the package routes
    /// do once a refresh lands, after a test edits the manifest.
    pub fn reload_packages(&mut self) -> Result<(), super::PackageReloadError> {
        self.reload_package_refresh_state()
    }

    /// Tell the open previews that `asset_ids` and the sources at `paths`
    /// were replaced, as an import, an undo or a redo of them does.
    pub fn replace_previewed_assets(&mut self, asset_ids: &[AssetId], paths: &[PathBuf]) {
        self.previews_assets_replaced(asset_ids, paths);
    }
}
