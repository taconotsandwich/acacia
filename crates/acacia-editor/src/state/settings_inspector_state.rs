use std::path::Path;

use super::inspector::InspectorField;
use super::value_format::{format_settings_value, read_settings_table, settings_csv_slots};
use super::EditorState;
use super::FieldHints;

impl EditorState {
    /// Build the inspector rows for the project-settings target: one section per
    /// injected settings category (group label = the category's display name),
    /// one editable row per schema field. Values come from the project's
    /// `settings/<scope>/<key>.acaciadata` file, falling back to an empty value
    /// when the file or key is absent (the schema carries no defaults). Fixed-size
    /// CSV array fields (e.g. the 32 layer-name slots) expand into one indexed
    /// row per slot.
    pub(super) fn settings_inspector_fields(&self) -> Vec<InspectorField> {
        use crate::settings_fields::{
            asset_type_for_settings_field, editor_kind_for_settings_field, indexed_csv_len,
            indexed_field_key, indexed_label, qualified_field_key,
        };

        let project_dir = Path::new(&self.project_path);
        let mut fields = Vec::new();

        for category in &self.settings_categories {
            let table = read_settings_table(project_dir, category.scope, &category.key);
            if category.key == "collision" {
                let presets = table
                    .as_ref()
                    .and_then(|table| table.get("presets"))
                    .and_then(acacia_binary::Value::as_table);
                for (index, (name, filter)) in presets.into_iter().flatten().enumerate() {
                    let mut row = InspectorField::new("Collision Presets", "Name", name);
                    row.field_key = format!("collision/presets[{index}].name");
                    row.editor_kind = "text".to_string();
                    row.editable = true;
                    fields.push(row);
                    for key in ["membership", "mask"] {
                        let mut row = InspectorField::new(
                            "Collision Presets",
                            format!("{name} {key}"),
                            filter
                                .get(key)
                                .map(format_settings_value)
                                .unwrap_or_default(),
                        );
                        row.field_key = format!("collision/presets[{index}].{key}");
                        row.editor_kind = "flags".to_string();
                        row.editable = true;
                        let mut descriptor = acacia_api_desc::field_descriptor!(
                            "mask",
                            "Mask",
                            acacia_api_desc::FieldType::U32
                        );
                        descriptor
                            .attributes
                            .push(acacia_api_desc::FieldAttribute::marker("PhysicsLayers"));
                        row.enum_variants = super::resolve_layer_names(project_dir, &descriptor);
                        fields.push(row);
                    }
                }
                let count = presets.map_or(0, |presets| presets.len());
                let mut row = InspectorField::new("Collision Presets", "Add Preset", "");
                row.field_key = format!("collision/presets[{count}].name");
                row.editor_kind = "text".to_string();
                row.editable = true;
                fields.push(row);
            }
            for section in &category.schema.sections {
                for field in &section.fields {
                    let (editor_kind, enum_variants, _editable) =
                        editor_kind_for_settings_field(&field.field_type, &field.variants);
                    let asset_type = asset_type_for_settings_field(&field.field_type);

                    if category.key == "tags" && field.key == "tags" {
                        let values = table
                            .as_ref()
                            .and_then(|table| table.get("tags"))
                            .and_then(acacia_binary::Value::as_array);
                        for (index, value) in values
                            .into_iter()
                            .flatten()
                            .map(|value| value.as_str().unwrap_or_default())
                            .chain(std::iter::once(""))
                            .enumerate()
                        {
                            let mut row = InspectorField::new(
                                &category.label,
                                if value.is_empty() { "Add Tag" } else { "Tag" },
                                value,
                            );
                            row.field_key = format!("tags/tags[{index}]");
                            row.editor_kind = "text".to_string();
                            row.editable = true;
                            fields.push(row);
                        }
                        continue;
                    }

                    if let Some(len) = indexed_csv_len(&category.key, &field.key) {
                        let slots = settings_csv_slots(table.as_ref(), &field.key, len);
                        for (index, slot_value) in slots.into_iter().enumerate() {
                            fields.push(InspectorField {
                                group: category.label.clone(),
                                name: indexed_label(&field.label, index),
                                value: slot_value,
                                raw_value: String::new(),
                                editable: true,
                                field_key: qualified_field_key(
                                    &category.key,
                                    &indexed_field_key(&field.key, index),
                                ),
                                // The category lives in `field_key`; `component`
                                // stays empty so the row groups as a plain
                                // (non-removable) settings section, not a
                                // removable component.
                                component: String::new(),
                                editor_kind: editor_kind.to_string(),
                                enum_variants: enum_variants.clone(),
                                option_values: Vec::new(),
                                is_script: false,
                                is_overridden: false,
                                revert_value: None,
                                array_index: index as i32,
                                // A fixed-size slot array (e.g. the 32 layer-name
                                // slots): the index *is* the layer number, so the
                                // row renders its indexed value widget but no
                                // move/remove structure strip.
                                fixed_size: true,
                                asset_type: asset_type.clone(),
                                hints: FieldHints::default(),
                            });
                        }
                        continue;
                    }

                    let value = table
                        .as_ref()
                        .and_then(|table| table.get(&field.key))
                        .map(format_settings_value)
                        .unwrap_or_default();
                    fields.push(InspectorField {
                        group: category.label.clone(),
                        name: field.label.clone(),
                        value,
                        raw_value: String::new(),
                        editable: true,
                        field_key: qualified_field_key(&category.key, &field.key),
                        component: String::new(),
                        editor_kind: editor_kind.to_string(),
                        enum_variants,
                        option_values: Vec::new(),
                        is_script: false,
                        is_overridden: false,
                        revert_value: None,
                        array_index: -1,
                        fixed_size: false,
                        asset_type,
                        hints: FieldHints::default(),
                    });
                }
            }
        }

        fields
    }
}
