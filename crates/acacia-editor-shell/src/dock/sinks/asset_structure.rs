use super::{vec_model, PanelSurfaces};
use acacia_editor::presentation::asset_structure::AssetStructurePanel;
pub(super) use acacia_editor::presentation::assets::selected_asset;
use acacia_editor::state::EditorPanelSnapshot;

pub(super) fn set_asset_structure(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let panel = AssetStructurePanel::from_snapshot(snapshot);
    let view = &snapshot.presentation.asset_structure;
    let structure = surfaces.asset_structure();
    structure.set_document_stamp(format!("{}\n{}", snapshot.project_path, panel.asset_id).into());
    let rename =
        acacia_editor::presentation::rename::RenameSession::ui_element(snapshot, &panel.asset_id);
    structure.set_renaming_ui_element_id(rename.map_or("", |edit| edit.target.as_str()).into());
    structure.set_renaming_ui_asset_id(rename.map_or("", |edit| edit.document.as_str()).into());
    structure.set_renaming_ui_text(rename.map_or("", |edit| edit.text.as_str()).into());
    structure.set_asset_structure_filter(view.filter.as_str().into());
    structure.set_asset_structure_collapsed(vec_model(
        view.collapsed.iter().map(|id| id.as_str().into()).collect(),
    ));
    structure.set_asset_structure_rows(vec_model(panel.rows.into_iter().map(Into::into).collect()));
    structure.set_asset_structure_target_name(panel.name.into());
    structure.set_asset_structure_status(panel.status.into());
    structure.set_asset_structure_kind(panel.kind.label().into());
    structure.set_asset_structure_selected_asset_id(panel.asset_id.into());
    structure.set_asset_structure_selected_id(panel.selected_id.into());
    structure.set_asset_structure_selected_html_id(panel.selected_html_id.into());
    structure.set_asset_structure_authorable(panel.authorable);
}
