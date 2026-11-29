use super::asset_structure::css_stylesheet::css_structure_id_exists;
use crate::authoring_source::{is_css_stylesheet_asset, read_css_asset_source};
use acacia_editor::presentation::inspector::{InspectorRow, blank_inspector_row};
use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
pub fn css_asset_inspector_rows(
    snapshot: &EditorPanelSnapshot,
    selected_structure_id: &str,
) -> Option<Vec<InspectorRow>> {
    let asset = css_asset_target_asset(snapshot)?;
    let (_source_file, css) = match read_css_asset_source(&snapshot.project_path, asset) {
        Ok(source) => source,
        Err(message) => return Some(vec![css_asset_note_row(asset, "Error", message.as_str())]),
    };
    let rules = crate::ui_document::stylesheet_rules(&css);
    let mut rows = Vec::new();
    rows.push(css_asset_note_row(
        asset,
        "Rules",
        rules.len().to_string().as_str(),
    ));
    if rules.is_empty() {
        rows.push(css_asset_note_row(asset, "Status", "No CSS rules found."));
        return Some(rows);
    }

    let selected_id = if css_structure_id_exists(&rules, selected_structure_id) {
        selected_structure_id.to_string()
    } else {
        "selector:0".to_string()
    };
    if let Some(rule_index) = selected_id
        .strip_prefix("selector:")
        .and_then(|value| value.parse::<usize>().ok())
    {
        if let Some(rule) = rules.get(rule_index) {
            rows.push(css_asset_field_row(
                asset,
                "Selector",
                format!("selector:{rule_index}").as_str(),
                rule.selector.as_str(),
            ));
            for (decl_index, declaration) in rule.declarations.iter().enumerate() {
                rows.push(css_asset_field_row(
                    asset,
                    declaration.property.as_str(),
                    format!("decl:{rule_index}:{decl_index}").as_str(),
                    declaration.value.as_str(),
                ));
            }
        }
    } else if let Some(rest) = selected_id.strip_prefix("decl:") {
        let mut parts = rest.split(':');
        let rule_index = parts.next().and_then(|value| value.parse::<usize>().ok())?;
        let decl_index = parts.next().and_then(|value| value.parse::<usize>().ok())?;
        let rule = rules.get(rule_index)?;
        let declaration = rule.declarations.get(decl_index)?;
        rows.push(css_asset_note_row(
            asset,
            "Selector",
            rule.selector.as_str(),
        ));
        rows.push(css_asset_field_row(
            asset,
            declaration.property.as_str(),
            format!("decl:{rule_index}:{decl_index}").as_str(),
            declaration.value.as_str(),
        ));
    }
    Some(rows)
}

fn css_asset_target_asset(snapshot: &EditorPanelSnapshot) -> Option<&AssetEntry> {
    match snapshot.inspector_target_type.as_str() {
        "asset" => snapshot.assets.iter().find(|asset| {
            asset.id == snapshot.inspector_target_id && is_css_stylesheet_asset(asset)
        }),
        _ => None,
    }
}

fn css_asset_note_row(asset: &AssetEntry, name: &str, value: &str) -> InspectorRow {
    let mut row = blank_inspector_row("none");
    row.group = String::from("CSS Stylesheet");
    row.name = String::from(name);
    row.value = String::from(value);
    row.raw_value = String::from(asset.id.as_str());
    row
}

fn css_asset_field_row(asset: &AssetEntry, name: &str, field: &str, value: &str) -> InspectorRow {
    let mut row = blank_inspector_row("css-stylesheet-field");
    row.group = String::from("CSS Stylesheet");
    row.name = String::from(name);
    row.value = String::from(value);
    row.editable = true;
    row.raw_value = String::from(asset.id.as_str());
    row.field_key = String::from(field);
    row
}
