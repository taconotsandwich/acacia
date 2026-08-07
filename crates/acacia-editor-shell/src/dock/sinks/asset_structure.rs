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
#[allow(unused_imports)]
pub(super) use node_asset::selected_node_asset_row;
pub(crate) use node_asset::is_node_asset;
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
mod tests {
    #[test]
    fn asset_kind_builders_are_split_from_asset_structure_root() {
        let root_src = include_str!("asset_structure.rs");
        let node_asset_src = include_str!("asset_structure/node_asset.rs");
        let ui_document_src = include_str!("asset_structure/ui_document.rs");
        let css_stylesheet_src = include_str!("asset_structure/css_stylesheet.rs");

        for module in [
            ("asset_structure/node_asset.rs", "mod node_asset;"),
            ("asset_structure/ui_document.rs", "mod ui_document;"),
            ("asset_structure/css_stylesheet.rs", "mod css_stylesheet;"),
        ] {
            let declaration = format!("{}{}{}{}", "#[path = \"", module.0, "\"]\n", module.1);
            assert!(
                root_src.contains(&declaration),
                "asset structure root must load `{}` through a focused module",
                module.0
            );
        }

        for helper in [
            "set_node_asset_structure",
            "is_node_asset",
            "read_node_asset_nodes",
            "selected_node_asset_row",
        ] {
            let signature = format!("{}{}", "fn ", helper);
            assert!(
                !root_src.contains(&signature),
                "asset structure root must not own node asset helper `{helper}`"
            );
            assert!(
                node_asset_src.contains(&signature),
                "node asset module must own helper `{helper}`"
            );
        }

        for helper in [
            "set_ui_document_structure",
            "selected_ui_structure_row",
            "flatten_ui_structure",
            "ui_document_outline_matches",
            "ui_structure_row",
        ] {
            let signature = format!("{}{}", "fn ", helper);
            assert!(
                !root_src.contains(&signature),
                "asset structure root must not own ui document helper `{helper}`"
            );
            assert!(
                ui_document_src.contains(&signature),
                "ui document module must own helper `{helper}`"
            );
        }

        for helper in [
            "set_css_stylesheet_structure",
            "is_css_stylesheet_asset",
            "read_css_asset_source",
            "selected_css_structure_row",
            "css_structure_id_exists",
            "flatten_css_structure",
            "css_structure_row",
        ] {
            // `(` disambiguates `is_css_stylesheet_asset` from the parent's own
            // `is_css_stylesheet_asset_cfg`, which legitimately stays in this file.
            let signature = format!("{}{}{}", "fn ", helper, "(");
            assert!(
                !root_src.contains(&signature),
                "asset structure root must not own css stylesheet helper `{helper}`"
            );
            assert!(
                css_stylesheet_src.contains(&signature),
                "css stylesheet module must own helper `{helper}`"
            );
        }

        let dispatcher = format!("{}{}", "pub(super) fn ", "set_asset_structure(");
        assert!(
            root_src.contains(&dispatcher),
            "asset structure root must keep the set_asset_structure dispatcher"
        );
    }
}
