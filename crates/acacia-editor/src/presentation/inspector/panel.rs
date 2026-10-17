use super::{
    blank_inspector_row, inspector_section_rows_for_mode, is_internal_node_section,
    InspectorOptions, InspectorRow, InspectorTarget,
};
#[cfg(feature = "editor-package-acacia-ui")]
use crate::presentation::asset_inspector::css_asset_inspector_rows;
use crate::presentation::asset_inspector::node_asset_inspector_rows;
#[cfg(feature = "editor-package-acacia-ui")]
use crate::presentation::ui_document::ui_document_inspector_rows;
use crate::presentation::{asset_structure::AssetStructurePanel, AssetElementSelection};
use crate::state::EditorPanelSnapshot;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectorPanel {
    pub rows: Vec<InspectorRow>,
    pub target: InspectorTarget,
    pub ui_selection: AssetElementSelection,
    pub ui_collapsed: bool,
}

impl InspectorPanel {
    pub fn from_snapshot(snapshot: &EditorPanelSnapshot, structure: &AssetStructurePanel) -> Self {
        let options = InspectorOptions::from_snapshot(snapshot);
        let selected_structure_id = if structure.asset_id == snapshot.inspector_target_id {
            structure.selected_id.as_str()
        } else {
            ""
        };
        #[cfg(feature = "editor-package-acacia-ui")]
        let ui_rows = {
            let view = &snapshot.presentation.inspector.ui_document;
            let selection = if structure.kind
                == crate::presentation::asset_structure::AssetStructureKind::UiDocument
                && structure.authorable
            {
                AssetElementSelection {
                    asset_id: structure.asset_id.clone(),
                    element_id: structure.selected_id.clone(),
                }
            } else {
                view.selection.clone()
            };
            ui_document_inspector_rows(
                snapshot,
                &selection.asset_id,
                &selection.element_id,
                view.collapsed,
            )
        };
        #[cfg(feature = "editor-package-acacia-ui")]
        let focused = ui_rows.as_ref().is_some_and(|rows| {
            rows.focused_element
                && structure.asset_id == rows.selected_asset_id
                && structure.selected_id == rows.selected_element_id
        });
        #[cfg(not(feature = "editor-package-acacia-ui"))]
        let focused = false;
        let mut panel = Self {
            rows: Vec::new(),
            target: InspectorTarget::from_snapshot(snapshot, selected_structure_id),
            ui_selection: AssetElementSelection::default(),
            ui_collapsed: false,
        };
        if !focused {
            for section in snapshot
                .inspector_sections
                .iter()
                .filter(|section| snapshot.inspector_debug || !is_internal_node_section(section))
            {
                panel.rows.extend(inspector_section_rows_for_mode(
                    section,
                    &options,
                    snapshot.inspector_debug,
                ));
            }
            if let Some(rows) = node_asset_inspector_rows(snapshot, selected_structure_id) {
                panel.rows.extend(rows);
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            if let Some(rows) = css_asset_inspector_rows(snapshot, selected_structure_id) {
                panel.rows.extend(rows);
            }
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        if let Some(rows) = ui_rows {
            if focused {
                panel.target = InspectorTarget {
                    id: snapshot.inspector_target_id.clone(),
                    name: rows.selected_element_label.clone(),
                    source: if rows.selected_asset_path.is_empty() {
                        format!("UI Document: {}", rows.selected_asset_name)
                    } else {
                        rows.selected_asset_path
                    },
                    target_type: "ui-element".into(),
                    kind: "UI Element".into(),
                    icon: "ui-document".into(),
                    has_selection: true,
                    enabled: true,
                    ..InspectorTarget::default()
                };
            }
            panel
                .ui_selection
                .select(&rows.selected_asset_id, &rows.selected_element_id);
            panel.ui_collapsed = snapshot.presentation.inspector.ui_document.collapsed;
            panel.rows.extend(rows.rows);
        }
        panel.target.stamp = serde_json::to_string(&(
            &snapshot.project_path,
            &snapshot.world_document_path,
            &snapshot.inspector_target_id,
            &panel.target.id,
            &panel.target.target_type,
            &panel.target.name,
            &panel.target.asset_labels,
        ))
        .expect("inspector target identity contains only serializable values");
        panel.rows.push(blank_inspector_row("inspector-actions"));
        let mut repeats = HashMap::new();
        for (index, row) in panel.rows.iter_mut().enumerate() {
            row.editable &=
                !(panel.target.target_type == "node" && snapshot.inspector_selection_count > 1);
            // The key leaves out everything an edit changes, the kind too: a
            // value naming an asset turns a text row into an asset row. Rows
            // that edit the same thing count in order, so every key is unique.
            let identity = serde_json::to_string(&(
                &snapshot.project_path,
                &snapshot.world_document_path,
                &snapshot.inspector_target_id,
                &panel.target.id,
                &panel.target.target_type,
                &row.group,
                &row.component,
                &row.field_key,
                row.script,
                row.array_index,
            ))
            .expect("inspector row key contains only serializable values");
            let repeat = repeats.entry(identity.clone()).or_insert(0usize);
            row.key = format!("{identity}#{repeat}");
            *repeat += 1;
            row.stamp = serde_json::to_string(&(
                &snapshot.project_path,
                &snapshot.world_document_path,
                &snapshot.inspector_target_id,
                &panel.target.id,
                &panel.target.target_type,
                (&row.group, &row.name, index),
                &row.component,
                &row.field_key,
                &row.editor_kind,
                row.script,
                &row.raw_value,
                &row.value,
                (&row.value_x, &row.value_y, &row.value_z, &row.value_w),
            ))
            .expect("inspector row identity contains only serializable values");
        }
        panel
    }
}
