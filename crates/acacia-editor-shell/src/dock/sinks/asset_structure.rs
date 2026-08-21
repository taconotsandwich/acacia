use std::path::{Path, PathBuf};

use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use slint::SharedString;

use crate::{AssetStructureContract, HierarchyRow};

use super::{vec_model, PanelSurfaces};

#[cfg(feature = "editor-package-acacia-ui")]
#[path = "asset_structure/css_stylesheet.rs"]
mod css_stylesheet;
#[path = "asset_structure/node_asset.rs"]
mod node_asset;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "asset_structure/ui_document.rs"]
mod ui_document;

#[cfg(feature = "editor-package-acacia-ui")]
#[allow(unused_imports)]
pub(super) use css_stylesheet::flatten_css_structure;
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) use css_stylesheet::{
    css_structure_id_exists, is_css_stylesheet_asset, read_css_asset_source,
    set_css_stylesheet_structure,
};
pub(crate) use node_asset::is_node_asset;
#[allow(unused_imports)]
pub(super) use node_asset::selected_node_asset_row;
pub(super) use node_asset::{read_node_asset_nodes, set_node_asset_structure};
#[cfg(feature = "editor-package-acacia-ui")]
#[allow(unused_imports)]
pub(super) use ui_document::flatten_ui_structure;
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) use ui_document::set_ui_document_structure;

#[cfg(feature = "editor-package-acacia-ui")]
use css_stylesheet::is_css_stylesheet_asset_cfg;
#[cfg(feature = "editor-package-acacia-ui")]
use ui_document::is_ui_document_asset_cfg;

pub(super) fn set_asset_structure(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let Some(asset) = selected_asset(snapshot) else {
        clear_asset_structure(
            surfaces.asset_structure(),
            "Select an asset to inspect its structure.",
        );
        return;
    };

    if is_node_asset(asset) {
        set_node_asset_structure(surfaces, snapshot, asset);
    } else if cfg!(feature = "editor-package-acacia-ui") && is_ui_document_asset_cfg(asset) {
        #[cfg(feature = "editor-package-acacia-ui")]
        set_ui_document_structure(surfaces, snapshot, asset);
    } else if cfg!(feature = "editor-package-acacia-ui") && is_css_stylesheet_asset_cfg(asset) {
        #[cfg(feature = "editor-package-acacia-ui")]
        set_css_stylesheet_structure(surfaces, snapshot, asset);
    } else {
        clear_asset_structure(surfaces.asset_structure(), asset_structure_empty_message());
    }
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
fn is_ui_document_asset_cfg(_asset: &AssetEntry) -> bool {
    false
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
fn is_css_stylesheet_asset_cfg(_asset: &AssetEntry) -> bool {
    false
}

#[cfg(feature = "editor-package-acacia-ui")]
fn asset_structure_empty_message() -> &'static str {
    "Select a Node asset, UI document, or CSS stylesheet."
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
fn asset_structure_empty_message() -> &'static str {
    "Select a Node asset to inspect its structure."
}

fn clear_asset_structure(structure: &AssetStructureContract, status: &str) {
    structure.set_asset_structure_rows(vec_model(Vec::<HierarchyRow>::new()));
    structure.set_asset_structure_target_name(SharedString::new());
    structure.set_asset_structure_status(SharedString::from(status));
    structure.set_asset_structure_kind(SharedString::new());
    structure.set_asset_structure_selected_asset_id(SharedString::new());
    structure.set_asset_structure_selected_id(SharedString::new());
    structure.set_asset_structure_selected_html_id(SharedString::new());
    structure.set_asset_structure_authorable(false);
}

pub(super) fn selected_asset(snapshot: &EditorPanelSnapshot) -> Option<&AssetEntry> {
    snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
}

fn project_source_file(project_path: &str, source: &str) -> Option<PathBuf> {
    let project_dir = Path::new(project_path);
    [
        project_dir.join(source),
        project_dir.join("assets").join(source),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

#[cfg(test)]
#[path = "../../tests/dock/sinks/asset_structure/mod.rs"]
mod tests;
