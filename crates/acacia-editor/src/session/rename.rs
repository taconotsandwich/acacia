use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::presentation::rename::{RenameKind, RenameSession};

impl EditorSession {
    pub fn begin_node_rename(&mut self, target: &str) {
        self.presentation.rename = None;
        let snapshot = self.snapshot();
        let nodes = snapshot.play_nodes.as_deref().unwrap_or(&snapshot.nodes);
        if let Some(node) = nodes.iter().find(|node| node.id == target) {
            self.presentation.rename = Some(RenameSession {
                project: snapshot.project_path,
                document: snapshot.world_document_path.unwrap_or_default(),
                kind: RenameKind::Node,
                target: target.to_owned(),
                text: node.name.clone(),
            });
        }
    }

    pub fn cancel_rename(&mut self, kind: RenameKind, target: &str) {
        if self
            .presentation
            .rename
            .as_ref()
            .is_some_and(|edit| edit.kind == kind && edit.target == target)
        {
            self.presentation.rename = None;
        }
    }

    pub fn finish_node_rename(&mut self, target: &str, text: &str) -> EditorCommandResult {
        if !self
            .presentation
            .rename
            .as_ref()
            .is_some_and(|edit| edit.kind == RenameKind::Node && edit.target == target)
        {
            return stale_rename();
        }
        let Some(edit) = self.presentation.rename.take() else {
            return stale_rename();
        };
        let snapshot = self.snapshot();
        if !edit.matches(
            &snapshot.project_path,
            snapshot.world_document_path.as_deref().unwrap_or_default(),
            RenameKind::Node,
            target,
        ) || !snapshot
            .play_nodes
            .as_deref()
            .unwrap_or(&snapshot.nodes)
            .iter()
            .any(|node| node.id == target)
        {
            return stale_rename();
        }
        self.rename_node(&edit.target, text)
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub fn begin_ui_element_rename(&mut self) {
        use crate::presentation::asset_structure::{AssetStructureKind, AssetStructurePanel};
        self.presentation.rename = None;
        let snapshot = self.snapshot();
        let panel = AssetStructurePanel::from_snapshot(&snapshot);
        if !snapshot.play_session_state.is_active()
            && panel.kind == AssetStructureKind::UiDocument
            && panel.authorable
            && !panel.selected_id.is_empty()
        {
            self.presentation.rename = Some(RenameSession {
                project: snapshot.project_path,
                document: panel.asset_id,
                kind: RenameKind::UiElement,
                target: panel.selected_id,
                text: panel.selected_html_id,
            });
        }
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub fn finish_ui_element_rename(
        &mut self,
        asset: &str,
        element: &str,
        text: &str,
    ) -> EditorCommandResult {
        if !self.presentation.rename.as_ref().is_some_and(|edit| {
            edit.kind == RenameKind::UiElement && edit.target == element && edit.document == asset
        }) {
            return stale_rename();
        }
        let Some(edit) = self.presentation.rename.take() else {
            return stale_rename();
        };
        if self.play_session_state().is_active()
            || !edit.matches(self.project_path(), asset, RenameKind::UiElement, element)
        {
            return stale_rename();
        }
        self.rename_ui_element_id(&edit.document, &edit.target, text)
    }
}

fn stale_rename() -> EditorCommandResult {
    EditorCommandResult::failed(
        "The rename target changed; the edit was discarded.",
        "rename",
        EditorCommandErrorKind::Validation,
        vec![
            EditorRefreshHint::World,
            EditorRefreshHint::Inspector,
            EditorRefreshHint::Assets,
        ],
    )
}

#[cfg(test)]
#[path = "../tests/session/rename.rs"]
mod tests;
