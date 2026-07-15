use std::path::Path;

use super::inspector::InspectorField;
use super::value_format::{format_settings_value, read_settings_table, settings_csv_slots};
use super::EditorState;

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
            for section in &category.schema.sections {
                for field in &section.fields {
                    let (editor_kind, enum_variants, _editable) =
                        editor_kind_for_settings_field(&field.field_type, &field.variants);
                    let asset_type = asset_type_for_settings_field(&field.field_type);

                    if let Some(len) = indexed_csv_len(&category.key, &field.key) {
                        let slots = settings_csv_slots(table.as_ref(), &field.key, len);
                        for (index, slot_value) in slots.into_iter().enumerate() {
                            fields.push(InspectorField {
                                group: category.label.clone(),
                                name: indexed_label(&field.label, index),
                                value: slot_value,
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
                    });
                }
            }
        }

        fields
    }
}
