use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::play::LiveNodeEdit;
use crate::presentation::asset_structure::AssetStructurePanel;
use crate::presentation::inspector::{InspectorPanel, InspectorRow};
use crate::state::{ComponentArrayOp, ConsoleEntry};

pub enum InspectorFieldEdit<'a> {
    Value(&'a str),
    Channel { index: usize, value: &'a str },
    Array(ComponentArrayOp),
    LayerBit { bit: u8, checked: bool },
}

pub enum InspectorNodeAction<'a> {
    AttachComponent(&'a str),
    AttachScript(&'a str),
    RemoveComponent(&'a str),
    ResetComponent(&'a str),
    DetachScript(&'a str),
    SetSectionEnabled { section: &'a str, enabled: bool },
    SetActive(bool),
    RevertProperty { component: &'a str, field: &'a str },
    RevertAll,
    ApplyNodeAsset,
    UnpackNodeAsset,
}

impl EditorSession {
    pub fn act_on_inspector_node(
        &mut self,
        stamp: &str,
        action: InspectorNodeAction<'_>,
    ) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let panel = InspectorPanel::from_snapshot(
            &snapshot,
            &AssetStructurePanel::from_snapshot(&snapshot),
        );
        if panel.target.stamp != stamp
            || panel.target.target_type != "node"
            || snapshot.inspector_selection_count > 1
        {
            return rejected("Inspector node changed or is not individually editable.");
        }
        let node = &panel.target.id;
        let live_edit = match action {
            InspectorNodeAction::SetActive(_) => Some(LiveNodeEdit::Active),
            InspectorNodeAction::SetSectionEnabled { section, .. } => {
                Some(if section.starts_with("script:") {
                    LiveNodeEdit::Scripts
                } else {
                    LiveNodeEdit::ComponentEnabled(section.to_string())
                })
            }
            _ => None,
        };
        let mut result = match action {
            InspectorNodeAction::AttachComponent(component) => {
                self.presentation.inspector.component_filter.clear();
                self.attach_component_to_node(node, component)
            }
            InspectorNodeAction::AttachScript(script) => {
                self.presentation.inspector.component_filter.clear();
                self.attach_script_to_node(node, script)
            }
            InspectorNodeAction::RemoveComponent(component) => {
                self.remove_component_from_node(node, component)
            }
            InspectorNodeAction::ResetComponent(component) => {
                self.reset_component_on_node(node, component)
            }
            InspectorNodeAction::DetachScript(script) => self.detach_script_from_node(node, script),
            InspectorNodeAction::SetSectionEnabled { section, enabled } => {
                self.set_section_enabled_on_node(node, section, enabled)
            }
            InspectorNodeAction::SetActive(active) => self.set_node_active(node, active),
            InspectorNodeAction::RevertProperty { component, field } => {
                self.revert_instance_property(node, component, field)
            }
            InspectorNodeAction::RevertAll => self.revert_all_instance_overrides(node),
            InspectorNodeAction::ApplyNodeAsset => self.apply_node_asset_overrides(node),
            InspectorNodeAction::UnpackNodeAsset => self.unpack_node_instance(node),
        };
        if let Some(edit) = live_edit.filter(|_| result.is_success()) {
            if let Err(error) = self.apply_live_node_edit(node, &edit) {
                self.push_console_entry(ConsoleEntry::warn(error, "play"));
                result.extend_refresh([EditorRefreshHint::Console]);
            }
        }
        result
    }

    pub fn rename_inspector_target(&mut self, stamp: &str, name: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let panel = InspectorPanel::from_snapshot(
            &snapshot,
            &AssetStructurePanel::from_snapshot(&snapshot),
        );
        if panel.target.stamp != stamp || !panel.target.can_rename {
            return rejected("Inspector target changed or cannot be renamed.");
        }
        match panel.target.target_type.as_str() {
            "node" if snapshot.inspector_selection_count <= 1 => {
                self.rename_node(&panel.target.id, name)
            }
            "asset" => self.rename_asset(&panel.target.id, name),
            _ => rejected("This inspector target cannot be renamed."),
        }
    }

    pub fn set_inspector_asset_labels(&mut self, stamp: &str, labels: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let panel = InspectorPanel::from_snapshot(
            &snapshot,
            &AssetStructurePanel::from_snapshot(&snapshot),
        );
        if panel.target.stamp != stamp || panel.target.target_type != "asset" {
            return rejected("Inspector asset changed; the stale labels were discarded.");
        }
        self.set_asset_labels(
            &panel.target.id,
            crate::presentation::assets::parse_labels(labels),
        )
    }

    /// Resolve the original displayed row against the current document before
    /// choosing its authoring command. Frontends pass the row identity unchanged.
    pub fn edit_inspector_field(
        &mut self,
        stamp: &str,
        edit: InspectorFieldEdit<'_>,
    ) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let structure = AssetStructurePanel::from_snapshot(&snapshot);
        let panel = InspectorPanel::from_snapshot(&snapshot, &structure);
        let Some(row) = panel.rows.iter().find(|row| row.stamp == stamp) else {
            return rejected("Inspector target changed; the stale edit was discarded.");
        };
        if !row.editable
            || (panel.target.target_type == "node" && snapshot.inspector_selection_count > 1)
        {
            return rejected("This inspector field is read-only.");
        }
        let live_edit = (panel.target.target_type == "node")
            .then(|| live_edit_for_row(row))
            .flatten();
        let mut result = match edit {
            InspectorFieldEdit::Value(value) => {
                self.commit_inspector_value(&panel, row, &row.field_key, value)
            }
            InspectorFieldEdit::Channel { index, value } => {
                let count = match row.editor_kind.as_str() {
                    "vec2" => 2,
                    "vec3" | "euler" => 3,
                    "vec4" | "quat" | "rgba" => 4,
                    _ => 0,
                };
                if index >= count {
                    return rejected("This inspector row has no such channel.");
                }
                let keys = [
                    &row.field_key_x,
                    &row.field_key_y,
                    &row.field_key_z,
                    &row.field_key_w,
                ];
                if row.editor_kind == "rgba" && keys.iter().any(|key| *key != keys[0]) {
                    self.commit_inspector_value(&panel, row, keys[index], value)
                } else {
                    let mut values = [
                        row.value_x.as_str(),
                        row.value_y.as_str(),
                        row.value_z.as_str(),
                        row.value_w.as_str(),
                    ];
                    values[index] = value;
                    self.commit_inspector_value(
                        &panel,
                        row,
                        &row.field_key,
                        &values[..count].join(", "),
                    )
                }
            }
            InspectorFieldEdit::Array(op) => {
                if panel.target.target_type != "node"
                    || row.fixed_size
                    || (row.editor_kind != "array-header" && row.array_index < 0)
                {
                    return rejected("This inspector row has no editable array structure.");
                }
                let path =
                    crate::presentation::inspector::array_path_from_field_key(&row.field_key);
                if row.script {
                    self.mutate_node_script_array(&panel.target.id, &row.component, path, op)
                } else {
                    self.mutate_node_component_array(&panel.target.id, &row.component, path, op)
                }
            }
            InspectorFieldEdit::LayerBit { bit, checked } => {
                if row.editor_kind != "flags" || bit >= 32 {
                    return rejected("Invalid layer-mask bit.");
                }
                let current = row.raw_value.trim().parse::<u32>().unwrap_or(0);
                let mask = if checked {
                    current | (1u32 << bit)
                } else {
                    current & !(1u32 << bit)
                };
                self.commit_inspector_value(&panel, row, &row.field_key, &mask.to_string())
            }
        };
        if let Some(edit) = live_edit.filter(|_| result.is_success()) {
            if let Err(error) = self.apply_live_node_edit(&panel.target.id, &edit) {
                self.push_console_entry(ConsoleEntry::warn(error, "play"));
                result.extend_refresh([EditorRefreshHint::Console]);
            }
        }
        result
    }

    fn commit_inspector_value(
        &mut self,
        panel: &InspectorPanel,
        row: &InspectorRow,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match row.editor_kind.as_str() {
            "reference-type" => {
                let Ok(type_id) = value.parse::<u64>() else {
                    return rejected("Invalid reference type.");
                };
                let type_id = (type_id != 0).then_some(type_id);
                if row.script {
                    return self.set_node_script_reference_type(
                        &panel.target.id,
                        &row.component,
                        field,
                        type_id,
                    );
                }
                return self.set_node_component_reference_type(
                    &panel.target.id,
                    &row.component,
                    field,
                    type_id,
                );
            }
            kind if kind.starts_with("node-asset-") => {
                self.presentation_mut()
                    .select_structure(&row.raw_value, &row.component);
                return self.set_node_asset_node_field(
                    &row.raw_value,
                    &row.component,
                    field,
                    value,
                );
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            "ui-element-field" => {
                self.presentation_mut()
                    .select_ui_element(&row.raw_value, &row.component);
                return self.set_ui_document_element_field(
                    &row.raw_value,
                    &row.component,
                    field,
                    value,
                );
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            "ui-stylesheet-field" => {
                self.presentation_mut()
                    .select_ui_element(&row.raw_value, &panel.ui_selection.element_id);
                return self.set_ui_document_stylesheet_field(
                    &row.raw_value,
                    &row.component,
                    field,
                    value,
                );
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            "css-stylesheet-field" => {
                self.presentation_mut()
                    .select_structure(&row.raw_value, field);
                return self.set_css_stylesheet_field(&row.raw_value, field, value);
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            kind if kind.starts_with("ui-style-") => {
                self.presentation_mut()
                    .select_ui_element(&row.raw_value, &row.component);
                return self.set_ui_document_style_property(
                    &row.raw_value,
                    &row.component,
                    field,
                    value,
                );
            }
            _ => {}
        }
        match panel.target.target_type.as_str() {
            "asset" => self.set_asset_field(&panel.target.id, field, value),
            "project-settings" => self.set_project_setting(field, value),
            "node" if row.script => {
                self.set_node_script_field(&panel.target.id, &row.component, field, value)
            }
            "node" if row.component.is_empty() => {
                self.set_node_transform_field(&panel.target.id, field, value)
            }
            "node" => self.set_node_component_field(&panel.target.id, &row.component, field, value),
            _ => rejected("This inspector field has no authoring target."),
        }
    }
}

/// The part of the world node a field row writes, or `None` for a row that
/// authors an asset the node only displays.
fn live_edit_for_row(row: &InspectorRow) -> Option<LiveNodeEdit> {
    let kind = row.editor_kind.as_str();
    if kind.starts_with("node-asset-") || kind.starts_with("ui-") || kind == "css-stylesheet-field"
    {
        return None;
    }
    Some(if row.script {
        LiveNodeEdit::Scripts
    } else if row.component.is_empty() {
        LiveNodeEdit::Transform
    } else {
        LiveNodeEdit::ComponentFields(row.component.clone())
    })
}

fn rejected(message: &str) -> EditorCommandResult {
    EditorCommandResult::failed(
        message,
        "inspector",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Inspector],
    )
}

#[cfg(test)]
#[path = "../tests/session/inspector_fields.rs"]
mod tests;
