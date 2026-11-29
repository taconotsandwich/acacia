#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameKind {
    Node,
    AssetElement,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameSession {
    pub project: String,
    pub document: String,
    pub kind: RenameKind,
    pub target: String,
    pub text: String,
}

impl RenameSession {
    pub fn world(snapshot: &crate::state::EditorPanelSnapshot) -> Option<&Self> {
        snapshot.presentation.rename.as_ref().filter(|edit| {
            edit.kind == RenameKind::Node
                && edit.project == snapshot.project_path
                && edit.document == snapshot.world_document_path.as_deref().unwrap_or_default()
                && snapshot
                    .play_nodes
                    .as_deref()
                    .unwrap_or(&snapshot.nodes)
                    .iter()
                    .any(|node| node.id == edit.target)
        })
    }

    pub fn asset_element<'a>(
        snapshot: &'a crate::state::EditorPanelSnapshot,
        asset: &str,
    ) -> Option<&'a Self> {
        snapshot.presentation.rename.as_ref().filter(|edit| {
            edit.kind == RenameKind::AssetElement
                && edit.project == snapshot.project_path
                && edit.document == asset
        })
    }

    pub fn matches(&self, project: &str, document: &str, kind: RenameKind, target: &str) -> bool {
        self.project == project
            && self.document == document
            && self.kind == kind
            && self.target == target
    }
}
