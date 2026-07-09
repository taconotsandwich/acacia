use std::path::Path;

use acacia_api_desc::FieldType;

use super::field_display::{format_component_field, format_component_toml};
use super::inspector::InspectorField;
use super::inspector_rows::raw_component_rows;
use super::{
    asset_type_for_field, editor_kind_for_descriptor_field, editor_kind_for_field,
    flags_attribute_names, resolve_layer_names, EditorState, Node, DISABLED_COMPONENT_KEY,
};

impl EditorState {
    pub(super) fn component_inspector_fields(&self, node: &Node) -> Vec<InspectorField> {
        let mut fields = Vec::new();
        for (component_name, component_value) in &node.components {
            if component_name == DISABLED_COMPONENT_KEY {
                continue;
            }
            let Some(descriptor) = self.find_component_descriptor(component_name) else {
                fields.extend(raw_component_rows(component_name, component_value));
                continue;
            };

            let group = if descriptor.display_name.is_empty() {
                component_name.as_str()
            } else {
                descriptor.display_name.as_str()
            };
            let stored_table = component_value.as_table();
            for field in &descriptor.fields {
                if !field.visibility.editor_visible {
                    continue;
                }
                let stored = stored_table.and_then(|table| table.get(&field.name));
                let value = format_component_field(&field.ty, stored, field.default_value.as_ref());
                let name = if field.display_name.is_empty() {
                    field.name.as_str()
                } else {
                    field.display_name.as_str()
                };
                let (editor_kind, mut enum_variants, editable) =
                    editor_kind_for_descriptor_field(field);
                // A layer-mask row carries its 32 resolved layer names in
                // `enum_variants` so the checklist popup can label each bit; the
                // shell decodes the raw mask in `value` against them.
                if editor_kind == "flags" {
                    enum_variants = resolve_layer_names(
                        Path::new(&self.project_path),
                        &flags_attribute_names(field).unwrap_or_default(),
                    );
                }

                // An array of an inline-editable element type expands into one
                // header row (element count) plus one editable row per element,
                // so each element can be edited in place via `name[i]`. This is
                // gated to non-instance nodes because nested writes on node_asset
                // members are not supported yet (mirrors the write-path guard in
                // `set_node_component_field`). Arrays of non-editable elements
                // (nested arrays, tables, bytes, custom) and instance members
                // keep the single read-only summary row below.
                if let FieldType::Array { element } = &field.ty {
                    let (elem_kind, elem_variants, elem_editable) = editor_kind_for_field(element);
                    if elem_editable && !self.expansion.contains_key(&node.id) {
                        let elements = stored.and_then(toml::Value::as_array);
                        let count = elements.map(Vec::len).unwrap_or(0);
                        fields.push(InspectorField {
                            group: group.to_string(),
                            name: name.to_string(),
                            value: count.to_string(),
                            editable: true,
                            field_key: field.name.clone(),
                            component: component_name.clone(),
                            editor_kind: "array-header".to_string(),
                            enum_variants: Vec::new(),
                            is_script: false,
                            is_overridden: false,
                            revert_value: None,
                            array_index: -1,
                            fixed_size: false,
                            asset_type: None,
                        });
                        if let Some(items) = elements {
                            for (index, item) in items.iter().enumerate() {
                                fields.push(InspectorField {
                                    group: group.to_string(),
                                    name: format!("[{index}]"),
                                    value: format_component_toml(element, item),
                                    editable: elem_editable,
                                    field_key: format!("{}[{index}]", field.name),
                                    component: component_name.clone(),
                                    editor_kind: elem_kind.to_string(),
                                    enum_variants: elem_variants.clone(),
                                    is_script: false,
                                    is_overridden: false,
                                    revert_value: None,
                                    array_index: index as i32,
                                    // Variable-length component array: keep the
                                    // move/remove structure strip.
                                    fixed_size: false,
                                    asset_type: asset_type_for_field(element),
                                });
                            }
                        }
                        continue;
                    }
                }

                // Override status: compare the effective value against the node_asset
                // baseline for this expanded node (only set for instance members).
                let (is_overridden, revert_value) = self
                    .expansion
                    .get(&node.id)
                    .map(|meta| {
                        let baseline_stored = meta
                            .source_baseline_components
                            .get(component_name)
                            .and_then(toml::Value::as_table)
                            .and_then(|table| table.get(&field.name));
                        let baseline = format_component_field(
                            &field.ty,
                            baseline_stored,
                            field.default_value.as_ref(),
                        );
                        if baseline == value {
                            (false, None)
                        } else {
                            (true, Some(baseline))
                        }
                    })
                    .unwrap_or((false, None));
                fields.push(InspectorField {
                    group: group.to_string(),
                    name: name.to_string(),
                    value,
                    editable,
                    // The backend routes on the descriptor field NAME, not the
                    // display name shown in `name` above.
                    field_key: field.name.clone(),
                    component: component_name.clone(),
                    editor_kind: editor_kind.to_string(),
                    enum_variants,
                    is_script: false,
                    is_overridden,
                    revert_value,
                    array_index: -1,
                    fixed_size: false,
                    asset_type: asset_type_for_field(&field.ty),
                });
            }
        }
        fields
    }
}
