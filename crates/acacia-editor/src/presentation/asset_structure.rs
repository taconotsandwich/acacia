use super::assets::selected_asset;
use super::hierarchy::HierarchyRow;
use crate::authoring_source::is_node_asset;
use crate::state::{AssetEntry, EditorPanelSnapshot, Node};

mod project;

pub fn selected_structure_row<T>(
    rows: &[T],
    requested_asset_id: &str,
    asset_id: &str,
    requested_row_id: &str,
    row_id: impl Fn(&T) -> &str,
) -> String {
    if requested_asset_id == asset_id && rows.iter().any(|row| row_id(row) == requested_row_id) {
        return requested_row_id.to_string();
    }
    String::new()
}

pub fn selected_node_asset_row(
    nodes: &[Node],
    requested_asset_id: &str,
    asset_id: &str,
    requested_node_id: &str,
) -> String {
    selected_structure_row(nodes, requested_asset_id, asset_id, requested_node_id, |node| &node.id)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssetStructurePanel {
    pub rows: Vec<HierarchyRow>,
    pub asset_id: String,
    pub selected_id: String,
    pub selected_html_id: String,
    pub name: String,
    pub kind: AssetStructureKind,
    pub status: String,
    pub authorable: bool,
}

impl AssetStructurePanel {
    pub fn from_snapshot(snapshot: &EditorPanelSnapshot) -> Self {
        let Some(asset) = selected_asset(snapshot) else {
            return Self::empty("Select an asset to inspect its structure.");
        };
        if let Some(panel) = crate::package::asset_structures()
            .into_iter()
            .find_map(|provider| (provider.panel)(snapshot))
        {
            return panel;
        }
        if is_node_asset(asset) {
            return project::node_asset(snapshot, asset);
        }
        Self::empty("Select a Node asset, UI document, or CSS stylesheet.")
    }

    pub fn for_asset(asset: &AssetEntry, kind: AssetStructureKind) -> Self {
        Self {
            asset_id: asset.id.clone(),
            name: asset.name.clone(),
            kind,
            ..Self::default()
        }
    }

    fn empty(status: &str) -> Self {
        Self {
            status: status.to_owned(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AssetStructureKind {
    #[default]
    None,
    NodeAsset,
    /// A package's structure, labelled by the package.
    Package(&'static str),
}

impl AssetStructureKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "",
            Self::NodeAsset => "Node Asset",
            Self::Package(label) => label,
        }
    }
}
