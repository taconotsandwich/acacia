use acacia_editor::authoring_source::{is_css_stylesheet_asset, read_css_asset_source};
use acacia_editor::presentation::asset_structure::css_stylesheet::{
    flatten_css_structure, selected_css_structure_row,
};

use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use slint::SharedString;

use crate::HierarchyRow;

use super::super::{vec_model, PanelSurfaces};

pub fn set_css_stylesheet_structure(
    surfaces: &PanelSurfaces,
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) {
    let structure = surfaces.asset_structure();
    let requested_asset_id = structure
        .get_asset_structure_selected_asset_id()
        .to_string();
    structure.set_asset_structure_selected_asset_id(SharedString::from(asset.id.as_str()));
    structure.set_asset_structure_target_name(SharedString::from(asset.name.as_str()));
    structure.set_asset_structure_kind(SharedString::from("CSS Stylesheet"));
    structure.set_asset_structure_authorable(false);

    match read_css_asset_source(&snapshot.project_path, asset) {
        Ok((_source_file, css)) => {
            let rules = acacia_editor::ui_document::stylesheet_rules(&css);
            let selected = selected_css_structure_row(
                &rules,
                requested_asset_id.as_str(),
                asset.id.as_str(),
                structure.get_asset_structure_selected_id().as_str(),
            );
            structure.set_asset_structure_selected_id(SharedString::from(selected.as_str()));
            let rows = flatten_css_structure(
                &rules,
                selected.as_str(),
                &snapshot.presentation.asset_structure.collapsed,
                &snapshot.presentation.asset_structure.filter,
            );
            structure
                .set_asset_structure_rows(vec_model(rows.into_iter().map(Into::into).collect()));
            structure.set_asset_structure_status(SharedString::from(if rules.is_empty() {
                "CSS stylesheet contains no rules."
            } else {
                ""
            }));
        }
        Err(message) => {
            structure.set_asset_structure_rows(vec_model(Vec::<HierarchyRow>::new()));
            structure.set_asset_structure_selected_id(SharedString::new());
            structure.set_asset_structure_status(SharedString::from(message.as_str()));
        }
    }
}

pub fn is_css_stylesheet_asset_cfg(asset: &AssetEntry) -> bool {
    is_css_stylesheet_asset(asset)
}
