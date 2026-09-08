use acacia_asset::{
    ImporterSettingType, ImporterSettingValue, ImporterSettings, ImporterSettingsSchema,
};

use crate::state::InspectorField;

use super::binding::ResolvedImportSettings;
use super::value::format_editor_value;

const IMPORT_GROUP: &str = "Import";

pub(super) fn render_import_settings(
    binding: &ResolvedImportSettings<'_>,
) -> Result<Vec<InspectorField>, String> {
    binding.schema.validate(binding.settings).map_err(|error| {
        format!(
            "invalid settings bound to importer '{}': {error}",
            binding.importer_id
        )
    })?;

    render_schema(binding.schema, binding.settings)
}

fn render_schema(
    schema: &ImporterSettingsSchema,
    settings: &ImporterSettings,
) -> Result<Vec<InspectorField>, String> {
    let mut rows = Vec::new();
    for (key, field) in schema.editable_fields() {
        let value = settings
            .get(key)
            .or_else(|| field.setting_type().optional_default())
            .ok_or_else(|| format!("complete importer settings are missing '/{key}'"))?;
        let path = vec![key.as_str()];
        render_setting(
            &mut rows,
            &path,
            &json_pointer(&path),
            field.setting_type(),
            value,
        )?;
    }
    Ok(rows)
}

fn render_setting(
    rows: &mut Vec<InspectorField>,
    label_path: &[&str],
    pointer: &str,
    setting_type: &ImporterSettingType,
    value: &ImporterSettingValue,
) -> Result<(), String> {
    if let ImporterSettingType::Optional {
        value: setting_type,
        ..
    } = setting_type
    {
        return render_setting(rows, label_path, pointer, setting_type, value);
    }
    if let ImporterSettingType::Object { fields } = setting_type {
        let ImporterSettingValue::Table(values) = value else {
            return Err(format!(
                "importer setting '{pointer}' does not match its object schema"
            ));
        };
        for (key, nested_type) in fields {
            let nested_value = values
                .get(key)
                .or_else(|| nested_type.optional_default())
                .ok_or_else(|| {
                    format!("complete importer settings are missing '{pointer}/{key}'")
                })?;
            let mut nested_label_path = label_path.to_vec();
            nested_label_path.push(key);
            let nested_pointer = format!("{pointer}/{}", escape_pointer_segment(key));
            render_setting(
                rows,
                &nested_label_path,
                &nested_pointer,
                nested_type,
                nested_value,
            )?;
        }
        return Ok(());
    }

    let (editor_kind, enum_variants) = editor_contract(setting_type);
    let mut row = InspectorField::new(
        IMPORT_GROUP,
        label_path
            .iter()
            .map(|segment| humanize(segment))
            .collect::<Vec<_>>()
            .join(" / "),
        format_editor_value(setting_type, value)?,
    );
    row.editable = true;
    row.field_key = pointer.to_string();
    row.editor_kind = editor_kind.to_string();
    row.enum_variants = enum_variants;
    rows.push(row);
    Ok(())
}

fn editor_contract(setting_type: &ImporterSettingType) -> (&'static str, Vec<String>) {
    if let ImporterSettingType::Optional { value, .. } = setting_type {
        return editor_contract(value);
    }
    match setting_type {
        ImporterSettingType::Boolean => ("bool", Vec::new()),
        ImporterSettingType::Choice { values } => ("enum", values.clone()),
        ImporterSettingType::Integer {
            minimum: Some(minimum),
            ..
        } if *minimum >= 0 => ("int", Vec::new()),
        ImporterSettingType::Integer { .. }
        | ImporterSettingType::Float { .. }
        | ImporterSettingType::String
        | ImporterSettingType::Array { .. }
        | ImporterSettingType::Map { .. }
        | ImporterSettingType::Object { .. } => ("text", Vec::new()),
        ImporterSettingType::Optional { .. } => unreachable!("optional types return above"),
    }
}

fn humanize(key: &str) -> String {
    key.split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => {
                    let mut title = first.to_uppercase().collect::<String>();
                    title.extend(characters);
                    title
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn json_pointer(path: &[&str]) -> String {
    path.iter()
        .map(|segment| format!("/{}", escape_pointer_segment(segment)))
        .collect()
}

fn escape_pointer_segment(segment: &str) -> String {
    segment.replace('~', "~0").replace('/', "~1")
}

#[cfg(test)]
#[path = "../../tests/project/import_settings/render/mod.rs"]
mod tests;
