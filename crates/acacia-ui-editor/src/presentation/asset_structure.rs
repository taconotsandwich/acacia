use acacia_editor::presentation::asset_structure::{AssetStructureKind, AssetStructurePanel};
use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
pub mod css_stylesheet;
pub mod ui_document;
pub(crate) fn ui_document(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> AssetStructurePanel {
    let mut panel = panel_for(asset, AssetStructureKind::Package("UI Document"));
    let outline =
        match crate::authoring_source::read_ui_document_outline(&snapshot.project_path, asset) {
            Ok(outline) => outline,
            Err(message) => {
                panel.status = message;
                return panel;
            }
        };
    panel.authorable = true;
    let selection = &snapshot.presentation.structure_selection;
    panel.selected_id = ui_document::selected_ui_structure_row(
        &outline,
        &selection.asset_id,
        &asset.id,
        &selection.element_id,
    );
    panel.selected_html_id = outline
        .iter()
        .find(|row| row.id == panel.selected_id)
        .map(|row| row.html_id.clone())
        .unwrap_or_default();
    let view = &snapshot.presentation.asset_structure;
    panel.rows = ui_document::flatten_ui_structure(
        &outline,
        &panel.selected_id,
        &view.collapsed,
        &view.filter,
    );
    if outline.is_empty() {
        panel.status = "UI document contains no authored elements.".into();
    }
    panel
}

pub(crate) fn css_stylesheet(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> AssetStructurePanel {
    let mut panel = panel_for(asset, AssetStructureKind::Package("CSS Stylesheet"));
    let css = match crate::authoring_source::read_css_asset_source(&snapshot.project_path, asset) {
        Ok((_, css)) => css,
        Err(message) => {
            panel.status = message;
            return panel;
        }
    };
    let rules = crate::ui_document::stylesheet_rules(&css);
    let selection = &snapshot.presentation.structure_selection;
    panel.selected_id = css_stylesheet::selected_css_structure_row(
        &rules,
        &selection.asset_id,
        &asset.id,
        &selection.element_id,
    );
    let view = &snapshot.presentation.asset_structure;
    panel.rows = css_stylesheet::flatten_css_structure(
        &rules,
        &panel.selected_id,
        &view.collapsed,
        &view.filter,
    );
    if rules.is_empty() {
        panel.status = "CSS stylesheet contains no rules.".into();
    }
    panel
}

fn panel_for(asset: &AssetEntry, kind: AssetStructureKind) -> AssetStructurePanel {
    AssetStructurePanel {
        asset_id: asset.id.clone(),
        name: asset.name.clone(),
        kind,
        ..AssetStructurePanel::default()
    }
}
