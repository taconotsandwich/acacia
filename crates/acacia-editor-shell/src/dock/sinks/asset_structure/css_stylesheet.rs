use std::collections::HashSet;
use std::path::{Path, PathBuf};

use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use slint::SharedString;

use crate::HierarchyRow;

use super::super::{id_set, vec_model, PanelSurfaces};
use super::project_source_file;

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

    match read_css_asset_source(snapshot, asset) {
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
                &id_set(&structure.get_asset_structure_collapsed()),
                structure.get_asset_structure_filter().as_str(),
            );
            structure.set_asset_structure_rows(vec_model(rows));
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

pub fn is_css_stylesheet_asset(asset: &AssetEntry) -> bool {
    asset.kind == "acacia.uicore.cascadingstylesheets"
        || css_stylesheet_source_path(&asset.path).is_some()
}

pub fn is_css_stylesheet_asset_cfg(asset: &AssetEntry) -> bool {
    is_css_stylesheet_asset(asset)
}

fn css_stylesheet_source_path(path: &str) -> Option<String> {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    let ext = Path::new(source)
        .extension()
        .and_then(|value| value.to_str())?;
    matches!(ext, "css").then(|| source.to_string())
}

pub fn read_css_asset_source(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Result<(PathBuf, String), String> {
    let source = css_stylesheet_source_path(&asset.path)
        .ok_or_else(|| format!("Asset {} is not a CSS stylesheet source.", asset.id))?;
    let source_file = project_source_file(&snapshot.project_path, &source)
        .ok_or_else(|| format!("CSS stylesheet source '{source}' was not found."))?;
    let css = std::fs::read_to_string(&source_file)
        .map_err(|err| format!("Failed to read {}: {err}", source_file.display()))?;
    Ok((source_file, css))
}

fn selected_css_structure_row(
    rules: &[acacia_editor::ui_document::UiStylesheetRule],
    requested_asset_id: &str,
    asset_id: &str,
    requested_id: &str,
) -> String {
    if requested_asset_id == asset_id && css_structure_id_exists(rules, requested_id) {
        return requested_id.to_string();
    }
    if rules.is_empty() {
        String::new()
    } else {
        "selector:0".to_string()
    }
}

pub fn css_structure_id_exists(
    rules: &[acacia_editor::ui_document::UiStylesheetRule],
    id: &str,
) -> bool {
    if let Some(rule) = id
        .strip_prefix("selector:")
        .and_then(|value| value.parse::<usize>().ok())
    {
        return rule < rules.len();
    }
    if let Some(rest) = id.strip_prefix("decl:") {
        let mut parts = rest.split(':');
        let Some(rule) = parts.next().and_then(|value| value.parse::<usize>().ok()) else {
            return false;
        };
        let Some(decl) = parts.next().and_then(|value| value.parse::<usize>().ok()) else {
            return false;
        };
        return parts.next().is_none()
            && rules
                .get(rule)
                .is_some_and(|rule| decl < rule.declarations.len());
    }
    false
}

pub fn flatten_css_structure(
    rules: &[acacia_editor::ui_document::UiStylesheetRule],
    selected_id: &str,
    collapsed: &HashSet<String>,
    filter: &str,
) -> Vec<HierarchyRow> {
    let filter = filter.trim().to_lowercase();
    let mut rows = Vec::new();
    for (rule_index, rule) in rules.iter().enumerate() {
        let rule_id = format!("selector:{rule_index}");
        let rule_matches = filter.is_empty() || rule.selector.to_lowercase().contains(&filter);
        let matching_decls = rule
            .declarations
            .iter()
            .enumerate()
            .filter(|(_, declaration)| {
                filter.is_empty()
                    || declaration.property.to_lowercase().contains(&filter)
                    || declaration.value.to_lowercase().contains(&filter)
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        if !rule_matches && matching_decls.is_empty() {
            continue;
        }

        let expanded = !collapsed.contains(&rule_id);
        let row_index = rows.len() as i32;
        rows.push(css_structure_row(
            rule_id.as_str(),
            rule.selector.as_str(),
            0,
            selected_id,
            row_index,
            !rule.declarations.is_empty(),
            expanded,
        ));

        if expanded || !filter.is_empty() {
            let declaration_indices = if filter.is_empty() {
                (0..rule.declarations.len()).collect::<Vec<_>>()
            } else {
                matching_decls
            };
            for decl_index in declaration_indices {
                let Some(declaration) = rule.declarations.get(decl_index) else {
                    continue;
                };
                let id = format!("decl:{rule_index}:{decl_index}");
                let name = format!("{}: {}", declaration.property, declaration.value);
                let row_index = rows.len() as i32;
                rows.push(css_structure_row(
                    id.as_str(),
                    name.as_str(),
                    1,
                    selected_id,
                    row_index,
                    false,
                    true,
                ));
            }
        }
    }
    rows
}

fn css_structure_row(
    id: &str,
    name: &str,
    depth: i32,
    selected_id: &str,
    index: i32,
    has_children: bool,
    expanded: bool,
) -> HierarchyRow {
    HierarchyRow {
        id: SharedString::from(id),
        name: SharedString::from(name),
        depth,
        selected: id == selected_id,
        index,
        has_children,
        expanded,
        active: true,
        script_count: 0,
        issue_count: 0,
        issue_tooltip: SharedString::new(),
        // Not a world node; the row-icon glyph is world-hierarchy-only (falls
        // back to the generic document glyph).
        icon_token: SharedString::new(),
    }
}
