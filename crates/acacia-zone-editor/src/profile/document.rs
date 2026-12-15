//! Lossless TOML document model, schema validation, and explicit cloning for `ZoneProfile` assets.

use std::collections::HashSet;
use std::path::Path;

use acacia_core::Asset;
use acacia_ecs::World;
use acacia_zone::{
    ZoneError, ZoneFieldBlock, ZoneFieldSchema, ZoneFieldValue, ZoneOverrideRegistry, ZoneProfile, ZoneResolveMode,
    ZoneValue,
};
use thiserror::Error;

use super::schema::{ZoneSchemaCatalog, ZoneSchemaOrigin};
use super::values::{
    format_field_display, parse_and_validate_field_value, validate_field_value, zone_field_value_to_toml_edit,
};

/// Errors produced when inspecting or editing a `ZoneProfile` `.acaciadata` document.
#[derive(Debug, Error)]
pub enum ZoneProfileError {
    #[error("{0}")]
    InvalidDocument(String),
    #[error("unknown zone override type '{0}'")]
    UnknownOverrideType(String),
    #[error("zone override block '{0}' already exists in this profile")]
    DuplicateOverrideType(String),
    #[error("zone override block '{0}' is not present in this profile")]
    MissingOverrideType(String),
    #[error("unknown field '{field}' on zone override '{type_name}'")]
    UnknownField { type_name: String, field: String },
    #[error("{0}")]
    Validation(String),
    #[error(transparent)]
    Zone(#[from] ZoneError),
}

/// Authoring view of one field inside a [`ProfileBlockView`].
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileFieldView {
    pub name: String,
    pub label: String,
    pub units: String,
    pub overrides: bool,
    pub value: ZoneFieldValue,
    pub display_value: String,
    pub raw_value: String,
    pub schema: Option<ZoneFieldSchema>,
    pub diagnostic: Option<String>,
}

/// Authoring view of one `[[overrides]]` block in a [`ZoneProfileDocument`].
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileBlockView {
    pub type_name: String,
    pub known: bool,
    pub owner: Option<String>,
    pub origin: Option<ZoneSchemaOrigin>,
    pub resolve_mode: Option<ZoneResolveMode>,
    pub fields: Vec<ProfileFieldView>,
    pub unknown_fields: Vec<String>,
    pub diagnostics: Vec<String>,
}

/// Parsed `.acaciadata` `ZoneProfile` preserving untouched known/unknown TOML blocks losslessly.
pub struct ZoneProfileDocument {
    doc: toml_edit::DocumentMut,
    pub blocks: Vec<ProfileBlockView>,
    pub diagnostics: Vec<String>,
}

impl ZoneProfileDocument {
    /// Parses `toml_text` against `catalog`, validating known blocks while preserving
    /// any unresolved/unknown `[[overrides]]` blocks untouched.
    pub fn parse(toml_text: &str, catalog: &ZoneSchemaCatalog) -> Result<Self, ZoneProfileError> {
        let doc = toml_text
            .parse::<toml_edit::DocumentMut>()
            .map_err(|err| ZoneProfileError::InvalidDocument(format!("invalid TOML: {err}")))?;

        let value: acacia_binary::Value = toml::from_str(toml_text)
            .map_err(|err| ZoneProfileError::InvalidDocument(format!("invalid TOML value: {err}")))?;
        let table = value
            .as_table()
            .ok_or_else(|| ZoneProfileError::InvalidDocument("zone profile must be a table".into()))?;
        if table.get("type").and_then(acacia_binary::Value::as_str) != Some(ZoneProfile::TYPE_NAME) {
            return Err(ZoneProfileError::InvalidDocument(format!(
                "document must declare type = \"{}\"",
                ZoneProfile::TYPE_NAME
            )));
        }
        for key in table.keys() {
            if key != "type" && key != "overrides" {
                return Err(ZoneProfileError::InvalidDocument(format!(
                    "unexpected top-level key '{key}' in zone profile"
                )));
            }
        }

        let encoded = acacia_binary::binary_value::encode(&value)
            .map_err(|err| ZoneProfileError::InvalidDocument(err.to_string()))?;
        let profile = ZoneProfile::decode(&encoded, &catalog.registry)?;

        let mut blocks = Vec::new();
        let mut diagnostics = Vec::new();
        if let Some(overrides) = table.get("overrides") {
            let items = overrides
                .as_array()
                .ok_or_else(|| ZoneProfileError::InvalidDocument("overrides must be an array of tables".into()))?;
            for item in items {
                let block_table = item
                    .as_table()
                    .ok_or_else(|| ZoneProfileError::InvalidDocument("override entry must be a table".into()))?;
                let view = build_block_view(block_table, catalog, &profile)?;
                diagnostics.extend(view.diagnostics.iter().cloned());
                blocks.push(view);
            }
        }

        Ok(Self {
            doc,
            blocks,
            diagnostics,
        })
    }

    /// Serializes the preserved TOML document back to text.
    pub fn to_toml(&self) -> String {
        self.doc.to_string()
    }

    /// Decodes the current document into a runtime/authoring [`ZoneProfile`].
    pub fn decode_profile(&self, registry: &ZoneOverrideRegistry) -> Result<ZoneProfile, ZoneProfileError> {
        let value: acacia_binary::Value =
            toml::from_str(&self.to_toml()).map_err(|err| ZoneProfileError::InvalidDocument(err.to_string()))?;
        let encoded = acacia_binary::binary_value::encode(&value)
            .map_err(|err| ZoneProfileError::InvalidDocument(err.to_string()))?;
        let profile = ZoneProfile::decode(&encoded, registry)?;
        profile.validate()?;
        Ok(profile)
    }

    /// Adds a known schema block initialized to `overrides = false` defaults.
    pub fn add_override_block(
        &mut self,
        type_name: &str,
        catalog: &ZoneSchemaCatalog,
    ) -> Result<bool, ZoneProfileError> {
        let Some(discovered) = catalog.get(type_name) else {
            return Err(ZoneProfileError::UnknownOverrideType(type_name.to_string()));
        };
        if self.blocks.iter().any(|block| block.type_name == type_name) {
            return Err(ZoneProfileError::DuplicateOverrideType(type_name.to_string()));
        }

        let mut next_doc = self.doc.clone();
        let mut table = toml_edit::Table::new();
        table["type_name"] = toml_edit::value(type_name);
        let mut fields_array = toml_edit::Array::new();
        for field in &discovered.schema.fields {
            let mut inline = toml_edit::InlineTable::new();
            inline.insert("name", toml_edit::Value::from(field.name.as_str()));
            inline.insert("overrides", toml_edit::Value::from(false));
            let val = zone_field_value_to_toml_edit(&field.default_value)
                .map_err(|error| ZoneProfileError::Validation(error.to_string()))?;
            inline.insert("value", val);
            fields_array.push_formatted(toml_edit::Value::InlineTable(inline));
        }
        table["fields"] = toml_edit::Item::Value(toml_edit::Value::Array(fields_array));

        let overrides = ensure_overrides_array(&mut next_doc)?;
        overrides.push(table);
        self.commit_next_doc(next_doc, catalog)?;
        Ok(true)
    }

    /// Removes the block matching `type_name` while leaving every other known
    /// and unknown `[[overrides]]` table untouched.
    pub fn remove_override_block(
        &mut self,
        type_name: &str,
        catalog: &ZoneSchemaCatalog,
    ) -> Result<bool, ZoneProfileError> {
        let mut next_doc = self.doc.clone();
        let Some(overrides) = next_doc
            .get_mut("overrides")
            .and_then(toml_edit::Item::as_array_of_tables_mut)
        else {
            return Err(ZoneProfileError::MissingOverrideType(type_name.to_string()));
        };
        let Some(index) = overrides
            .iter()
            .position(|table| table.get("type_name").and_then(|v| v.as_str()) == Some(type_name))
        else {
            return Err(ZoneProfileError::MissingOverrideType(type_name.to_string()));
        };
        overrides.remove(index);
        if overrides.is_empty() {
            next_doc.remove("overrides");
        }
        self.commit_next_doc(next_doc, catalog)?;
        Ok(true)
    }

    /// Updates `overrides: bool` on one field of a known block.
    pub fn set_field_override(
        &mut self,
        type_name: &str,
        field_name: &str,
        overrides: bool,
        catalog: &ZoneSchemaCatalog,
    ) -> Result<bool, ZoneProfileError> {
        let field_schema = require_known_field(catalog, type_name, field_name)?;
        let current_block = self
            .blocks
            .iter()
            .find(|b| b.type_name == type_name)
            .ok_or_else(|| ZoneProfileError::MissingOverrideType(type_name.to_string()))?;
        let current_field = current_block
            .fields
            .iter()
            .find(|f| f.name == field_name)
            .ok_or_else(|| ZoneProfileError::UnknownField {
                type_name: type_name.to_string(),
                field: field_name.to_string(),
            })?;
        if current_field.overrides == overrides {
            return Ok(false);
        }
        let val = zone_field_value_to_toml_edit(&current_field.value)
            .map_err(|error| ZoneProfileError::Validation(error.to_string()))?;
        let mut next_doc = self.doc.clone();
        upsert_block_field(&mut next_doc, type_name, &field_schema.name, overrides, val)?;
        self.commit_next_doc(next_doc, catalog)?;
        Ok(true)
    }

    /// Validates `raw_value` against all rules for `field_name` and updates it atomically.
    pub fn set_field_value(
        &mut self,
        type_name: &str,
        field_name: &str,
        raw_value: &str,
        catalog: &ZoneSchemaCatalog,
        project_dir: Option<&Path>,
    ) -> Result<bool, ZoneProfileError> {
        let field_schema = require_known_field(catalog, type_name, field_name)?;
        let parsed = parse_and_validate_field_value(field_schema, raw_value, project_dir)
            .map_err(|error| ZoneProfileError::Validation(error.to_string()))?;
        validate_field_value(field_schema, &parsed, project_dir)
            .map_err(|error| ZoneProfileError::Validation(error.to_string()))?;

        let current_block = self
            .blocks
            .iter()
            .find(|b| b.type_name == type_name)
            .ok_or_else(|| ZoneProfileError::MissingOverrideType(type_name.to_string()))?;
        let current_overrides = current_block
            .fields
            .iter()
            .find(|f| f.name == field_name)
            .map(|f| f.overrides)
            .unwrap_or(false);
        let current_value = current_block
            .fields
            .iter()
            .find(|f| f.name == field_name)
            .map(|f| &f.value);
        if current_value == Some(&parsed) {
            return Ok(false);
        }

        let val = zone_field_value_to_toml_edit(&parsed)
            .map_err(|error| ZoneProfileError::Validation(error.to_string()))?;
        let mut next_doc = self.doc.clone();
        upsert_block_field(&mut next_doc, type_name, field_name, current_overrides, val)?;
        self.commit_next_doc(next_doc, catalog)?;
        Ok(true)
    }

    fn commit_next_doc(
        &mut self,
        next_doc: toml_edit::DocumentMut,
        catalog: &ZoneSchemaCatalog,
    ) -> Result<(), ZoneProfileError> {
        let next_text = next_doc.to_string();
        let reparsed = Self::parse(&next_text, catalog)?;
        let _ = reparsed.decode_profile(&catalog.registry)?;
        *self = reparsed;
        Ok(())
    }
}

/// Explicitly clones a [`ZoneProfile`] into an independent instance whose edits
/// never alias or mutate the source profile.
pub fn clone_profile(source: &ZoneProfile) -> ZoneProfile {
    source.clone()
}

/// Explicitly clones a published runtime `ZoneProfile` asset from `world` if loaded.
pub fn clone_runtime_profile(world: &World, asset_id: acacia_core::AssetId) -> Option<ZoneProfile> {
    let handle = ZoneProfile::load(world, asset_id);
    handle.get().as_deref().map(clone_profile)
}

/// Validates and round-trips TOML profile bytes into an independent copy while
/// preserving unknown blocks.
pub fn clone_profile_document_bytes(
    toml_bytes: &[u8],
    catalog: &ZoneSchemaCatalog,
) -> Result<Vec<u8>, ZoneProfileError> {
    let text = std::str::from_utf8(toml_bytes)
        .map_err(|_| ZoneProfileError::InvalidDocument("zone profile is not valid UTF-8".into()))?;
    let parsed = ZoneProfileDocument::parse(text, catalog)?;
    let _ = parsed.decode_profile(&catalog.registry)?;
    Ok(parsed.to_toml().into_bytes())
}

fn require_known_field<'a>(
    catalog: &'a ZoneSchemaCatalog,
    type_name: &str,
    field_name: &str,
) -> Result<&'a ZoneFieldSchema, ZoneProfileError> {
    let Some(discovered) = catalog.get(type_name) else {
        return Err(ZoneProfileError::UnknownOverrideType(type_name.to_string()));
    };
    discovered
        .schema
        .fields
        .iter()
        .find(|f| f.name == field_name)
        .ok_or_else(|| ZoneProfileError::UnknownField {
            type_name: type_name.to_string(),
            field: field_name.to_string(),
        })
}

fn build_block_view(
    block_table: &acacia_binary::Table,
    catalog: &ZoneSchemaCatalog,
    profile: &ZoneProfile,
) -> Result<ProfileBlockView, ZoneProfileError> {
    let type_name = block_table
        .get("type_name")
        .and_then(acacia_binary::Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| ZoneProfileError::InvalidDocument("override block missing type_name".into()))?
        .to_string();

    let Some(discovered) = catalog.get(&type_name) else {
        let fields = read_opaque_fields(block_table);
        let diagnostic = format!("Unresolved zone override type '{type_name}'; preserved losslessly on save.");
        return Ok(ProfileBlockView {
            type_name,
            known: false,
            owner: None,
            origin: None,
            resolve_mode: None,
            fields,
            unknown_fields: Vec::new(),
            diagnostics: vec![diagnostic],
        });
    };

    let schema = &discovered.schema;
    let binding = catalog.registry.bind(&type_name)?;
    let block: ZoneFieldBlock = profile
        .get(&binding)?
        .ok_or_else(|| ZoneProfileError::InvalidDocument(format!("missing decoded block '{type_name}'")))?;

    let mut unknown_fields = Vec::new();
    let known_names: HashSet<&str> = schema.fields.iter().map(|f| f.name.as_str()).collect();
    if let Some(raw_fields) = block_table.get("fields").and_then(acacia_binary::Value::as_array) {
        for entry in raw_fields {
            if let Some(name) = entry
                .as_table()
                .and_then(|t| t.get("name"))
                .and_then(acacia_binary::Value::as_str)
                && !known_names.contains(name)
            {
                unknown_fields.push(name.to_string());
            }
        }
    }

    let mut diagnostics = Vec::new();
    if !unknown_fields.is_empty() {
        diagnostics.push(format!(
            "Override '{type_name}' contains unknown fields: {}",
            unknown_fields.join(", ")
        ));
    }

    let mut fields = Vec::with_capacity(schema.fields.len());
    for field_schema in &schema.fields {
        let ZoneValue { overrides, value } = block.get(&field_schema.name)?;
        let diagnostic = validate_field_value(field_schema, &value, None)
            .err()
            .map(|error| error.to_string());
        if let Some(msg) = &diagnostic {
            diagnostics.push(msg.clone());
        }
        let formatted = format_field_display(field_schema, &value);
        fields.push(ProfileFieldView {
            name: field_schema.name.clone(),
            label: field_schema.label.clone(),
            units: field_schema.units.clone(),
            overrides,
            value,
            display_value: formatted.clone(),
            raw_value: formatted,
            schema: Some(field_schema.clone()),
            diagnostic,
        });
    }

    Ok(ProfileBlockView {
        type_name,
        known: true,
        owner: Some(discovered.owner.clone()),
        origin: Some(discovered.origin),
        resolve_mode: Some(schema.resolve_mode),
        fields,
        unknown_fields,
        diagnostics,
    })
}

fn read_opaque_fields(block_table: &acacia_binary::Table) -> Vec<ProfileFieldView> {
    let Some(items) = block_table.get("fields").and_then(acacia_binary::Value::as_array) else {
        return Vec::new();
    };
    let mut fields = Vec::new();
    for item in items {
        let Some(entry) = item.as_table() else {
            continue;
        };
        let Some(name) = entry.get("name").and_then(acacia_binary::Value::as_str) else {
            continue;
        };
        let overrides = entry
            .get("overrides")
            .and_then(acacia_binary::Value::as_bool)
            .unwrap_or(false);
        let raw_display = entry.get("value").map(format_binary_value).unwrap_or_default();
        fields.push(ProfileFieldView {
            name: name.to_string(),
            label: name.to_string(),
            units: String::new(),
            overrides,
            value: ZoneFieldValue::NameReference(raw_display.clone()),
            display_value: raw_display.clone(),
            raw_value: raw_display,
            schema: None,
            diagnostic: None,
        });
    }
    fields
}

fn format_binary_value(value: &acacia_binary::Value) -> String {
    match value {
        acacia_binary::Value::Boolean(v) => v.to_string(),
        acacia_binary::Value::Integer(v) => v.to_string(),
        acacia_binary::Value::Float(v) => v.to_string(),
        acacia_binary::Value::String(v) | acacia_binary::Value::Datetime(v) => v.clone(),
        acacia_binary::Value::Array(items) => format!(
            "[{}]",
            items.iter().map(format_binary_value).collect::<Vec<_>>().join(", ")
        ),
        acacia_binary::Value::Table(entries) => format!(
            "{{ {} }}",
            entries
                .iter()
                .map(|(k, v)| format!("{k} = {}", format_binary_value(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn ensure_overrides_array(doc: &mut toml_edit::DocumentMut) -> Result<&mut toml_edit::ArrayOfTables, ZoneProfileError> {
    if doc.get("overrides").is_none() {
        doc.insert(
            "overrides",
            toml_edit::Item::ArrayOfTables(toml_edit::ArrayOfTables::new()),
        );
    }
    doc.get_mut("overrides")
        .and_then(toml_edit::Item::as_array_of_tables_mut)
        .ok_or_else(|| ZoneProfileError::InvalidDocument("overrides must be an array of tables".into()))
}

fn upsert_block_field(
    doc: &mut toml_edit::DocumentMut,
    type_name: &str,
    field_name: &str,
    overrides: bool,
    value: toml_edit::Value,
) -> Result<(), ZoneProfileError> {
    let blocks = ensure_overrides_array(doc)?;
    let Some(block) = blocks
        .iter_mut()
        .find(|table| table.get("type_name").and_then(|v| v.as_str()) == Some(type_name))
    else {
        return Err(ZoneProfileError::MissingOverrideType(type_name.to_string()));
    };
    if block.get("fields").is_none() {
        block["fields"] = toml_edit::Item::Value(toml_edit::Value::Array(toml_edit::Array::new()));
    }
    let Some(fields) = block.get_mut("fields").and_then(toml_edit::Item::as_array_mut) else {
        return Err(ZoneProfileError::InvalidDocument(format!(
            "override '{type_name}' fields must be an array"
        )));
    };
    for item in fields.iter_mut() {
        if let Some(inline) = item.as_inline_table_mut()
            && inline.get("name").and_then(|v| v.as_str()) == Some(field_name)
        {
            inline.insert("overrides", toml_edit::Value::from(overrides));
            inline.insert("value", value);
            return Ok(());
        }
    }
    let mut inline = toml_edit::InlineTable::new();
    inline.insert("name", toml_edit::Value::from(field_name));
    inline.insert("overrides", toml_edit::Value::from(overrides));
    inline.insert("value", value);
    fields.push_formatted(toml_edit::Value::InlineTable(inline));
    Ok(())
}
