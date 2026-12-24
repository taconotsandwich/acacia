//! Asset editing batches. Between StartAssetEditing and the
//! StopAssetEditing that ends the outermost batch, imports wait; that stop
//! runs them as one import, which is one undo step. A host that imports in
//! the background ends the batch with `end_asset_editing` and runs them
//! there.

use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};

/// The open asset editing batches and the imports they hold.
#[derive(Debug, Default)]
pub(super) struct AssetEditing {
    depth: usize,
    held: HeldAssetImports,
}

/// The imports asset editing batches held: one import of `paths`, from
/// scratch when `force` holds.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HeldAssetImports {
    pub paths: Vec<String>,
    pub force: bool,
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
        match self.end_asset_editing() {
            Ok(held) => self.import_assets(&held.paths, held.force).0,
            Err(answer) => answer,
        }
    }

    /// End the innermost asset editing batch and answer the imports the
    /// batches held when it ends the outermost, for the caller to run as one
    /// import. When none is left to run, answers the stop's result: refused
    /// when no batch is open, else that no imports ran.
    pub fn end_asset_editing(&mut self) -> Result<HeldAssetImports, EditorCommandResult> {
        let editing = &mut self.asset_editing;
        let Some(depth) = editing.depth.checked_sub(1) else {
            return Err(EditorCommandResult::failed(
                "StopAssetEditing has no StartAssetEditing to end.",
                "assets",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Console],
            ));
        };
        editing.depth = depth;
        if depth > 0 || editing.held.paths.is_empty() {
            return Err(EditorCommandResult::no_op("No imports ran.", "assets", Vec::new()));
        }
        Ok(std::mem::take(&mut editing.held))
    }

    /// Hold an import of `paths` in the open asset editing batch; `false`
    /// when no batch is open.
    pub(super) fn hold_asset_import(&mut self, paths: &[String], force: bool) -> bool {
        let editing = &mut self.asset_editing;
        if editing.depth == 0 {
            return false;
        }
        for path in paths {
            if !editing.held.paths.contains(path) {
                editing.held.paths.push(path.clone());
            }
        }
        editing.held.force |= force;
        true
    }
}
