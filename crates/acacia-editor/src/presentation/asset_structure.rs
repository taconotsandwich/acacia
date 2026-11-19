use super::assets::selected_asset;
use super::hierarchy::HierarchyRow;
use crate::authoring_source::is_node_asset;
use crate::state::{EditorPanelSnapshot, Node};

mod project;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub mod skeleton;

#[cfg(feature = "editor-package-acacia-ui")]
pub mod css_stylesheet;
#[cfg(feature = "editor-package-acacia-ui")]
pub mod ui_document;

pub fn selected_node_asset_row(
    nodes: &[Node],
    requested_asset_id: &str,
    asset_id: &str,
    requested_node_id: &str,
) -> String {
    if requested_asset_id == asset_id && nodes.iter().any(|node| node.id == requested_node_id) {
        return requested_node_id.to_string();
    }
    String::new()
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
        #[cfg(feature = "editor-package-acacia-animation3d")]
        if let Some(panel) = skeleton::panel(snapshot) {
            return panel;
        }
        if is_node_asset(asset) {
            return project::node_asset(snapshot, asset);
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        {
            if crate::authoring_source::is_ui_document_asset(asset) {
                return project::ui_document(snapshot, asset);
            }
            if crate::authoring_source::is_css_stylesheet_asset(asset) {
                return project::css_stylesheet(snapshot, asset);
            }
            Self::empty("Select a Node asset, UI document, or CSS stylesheet.")
        }
        #[cfg(not(feature = "editor-package-acacia-ui"))]
        Self::empty("Select a Node asset to inspect its structure.")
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
    #[cfg(feature = "editor-package-acacia-animation3d")]
    Skeleton,
    #[cfg(feature = "editor-package-acacia-ui")]
    UiDocument,
    #[cfg(feature = "editor-package-acacia-ui")]
    CssStylesheet,
}

impl AssetStructureKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "",
            Self::NodeAsset => "Node Asset",
            #[cfg(feature = "editor-package-acacia-animation3d")]
            Self::Skeleton => "Skeleton",
            #[cfg(feature = "editor-package-acacia-ui")]
            Self::UiDocument => "UI Document",
            #[cfg(feature = "editor-package-acacia-ui")]
            Self::CssStylesheet => "CSS Stylesheet",
        }
    }
}
