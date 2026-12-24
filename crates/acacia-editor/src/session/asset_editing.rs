//! Asset editing batches. Between StartAssetEditing and the
//! StopAssetEditing that ends the outermost batch, imports wait; that stop
//! runs them as one import, which is one undo step.

use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};

/// The open asset editing batches and the imports they hold.
#[derive(Debug, Default)]
pub(super) struct AssetEditing {
    depth: usize,
    paths: Vec<String>,
    force: bool,
}

impl EditorSession {
    /// Open an asset editing batch, inside any batch already open.
    pub fn start_asset_editing(&mut self) -> EditorCommandResult {
        self.asset_editing.depth += 1;
        EditorCommandResult::succeeded(
            "Imports wait for StopAssetEditing.",
            "assets",
            vec![EditorRefreshHint::Console],
        )
    }

    /// Whether an asset editing batch is open, so imports wait for it.
    pub fn asset_editing(&self) -> bool {
        self.asset_editing.depth > 0
    }

    /// End the innermost asset editing batch. Ending the outermost runs the
    /// imports the batches held as one import, one undo step.
    pub fn stop_asset_editing(&mut self) -> EditorCommandResult {
        let editing = &mut self.asset_editing;
        let Some(depth) = editing.depth.checked_sub(1) else {
            return EditorCommandResult::failed(
                "StopAssetEditing has no StartAssetEditing to end.",
                "assets",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Console],
            );
        };
        editing.depth = depth;
        if depth > 0 || editing.paths.is_empty() {
            return EditorCommandResult::no_op("No imports ran.", "assets", Vec::new());
        }
        let paths = std::mem::take(&mut editing.paths);
        let force = std::mem::take(&mut editing.force);
        self.import_assets(&paths, force).0
    }

    /// Hold an import of `paths` in the open asset editing batch; `false`
    /// when no batch is open.
    pub(super) fn hold_asset_import(&mut self, paths: &[String], force: bool) -> bool {
        let editing = &mut self.asset_editing;
        if editing.depth == 0 {
            return false;
        }
        for path in paths {
            if !editing.paths.contains(path) {
                editing.paths.push(path.clone());
            }
        }
        editing.force |= force;
        true
    }
}
