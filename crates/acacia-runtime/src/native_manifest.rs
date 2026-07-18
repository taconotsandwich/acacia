//! The editor-facing *native behaviour manifest* for Rust scripts.
//!
//! The C# scripting pipeline writes the editor a `behavior_manifest.json` (the
//! attach list) plus a `descriptor_manifest.json` (the per-script field set), and
//! the editor reads both to populate the Inspector's script-attach list and its
//! typed field editors. Rust scripts have no C# build step to produce those, so
//! this module is their equivalent: it extracts everything the editor needs from
//! the already-built host-side [`NativeScriptRegistry`] and writes a single
//! `native_behavior_manifest.json` beside the C# manifests.
//!
//! Unlike the C# side, one file carries *both* the behaviour rows and their
//! inline fields: a Rust script's field metadata is already in the registry (the
//! derive stamped each `#[field]`'s [`FieldKind`] and its `Default` value into the
//! v1 ABI record), so there is nothing to split across two files.
//!
//! # The shape, and who reads it
//!
//! The JSON mirrors the C# `behavior_manifest.json` field names (camelCase,
//! `schemaVersion`/`fullName`/`typeId`/`callbackMask`/`dimension`) and embeds each
//! field as an [`acacia_api_desc::FieldDescriptor`] - the *same* descriptor model
//! the C# `descriptor_manifest.json` uses and the editor already renders for
//! components and C# scripts. So on the editor side a native behaviour becomes an
//! ordinary `ScriptBehaviorEntry` and rides the existing attach / seed / field-
//! editor / write-back machinery unchanged; the editor keeps its own mirror
//! `Deserialize` structs (it must not depend on this crate), and the two meet at
//! this JSON shape.
//!
//! # Where it is written (the emission point)
//!
//! The manifest is emitted from the editor's native-plugin load path
//! ([`crate::native_play_plugins::setup_native_play_plugins`]): once a play session
//! has `dlopen`ed the project's plugins and wired their scripts into one registry,
//! that registry is *exactly* the built plugin's script set, so extracting the
//! manifest there guarantees it reflects the code that just loaded. It is written
//! into the project's editor script-output dir (the same
//! `build/editor/debug/scripts-native/` the C# manifests live in), so the next
//! project load shows the Rust scripts in the attach list. A rebuild is picked up
//! the next time play is entered - the documented "refresh on play" cadence, the
//! native analogue of the C# "Build Scripts" step.

use std::path::Path;

use acacia_api_desc::{DescriptorValue, FieldDescriptor, FieldType, FieldVisibility};
use acacia_script_rs::{FieldKind, NativeScriptRegistry};
use serde::{Deserialize, Serialize};

/// The native behaviour manifest schema version. Bumped only alongside a
/// coordinated editor-reader change, exactly like the C# `schemaVersion`.
pub(crate) const NATIVE_BEHAVIOR_SCHEMA_V1: u32 = 1;

/// The manifest filename, written beside the C# `behavior_manifest.json` in the
/// editor script-output dir.
pub(crate) const NATIVE_BEHAVIOR_MANIFEST_FILE: &str = "native_behavior_manifest.json";

/// The whole manifest: a versioned header plus every registered Rust script's
/// behaviour row. `Deserialize` is derived only so tests can round-trip it; the
/// editor deserializes into its own mirror structs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NativeBehaviorManifest {
    #[serde(rename = "schemaVersion")]
    pub(crate) schema_version: u32,
    pub(crate) behaviors: Vec<NativeBehaviorEntry>,
}

/// One Rust script's behaviour row: its identity, callback mask, node dimension,
/// and inline authored fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NativeBehaviorEntry {
    /// The derived `<crate>::<Type>` identity name.
    #[serde(rename = "fullName")]
    pub(crate) full_name: String,
    /// The last `::` segment of `full_name`, the inspector's display label.
    pub(crate) name: String,
    /// The script's id in the shared cross-language hash space.
    #[serde(rename = "typeId")]
    pub(crate) type_id: u64,
    /// The implemented-callback bitmask.
    #[serde(rename = "callbackMask")]
    pub(crate) callback_mask: u8,
    /// The node dimension. Rust scripts bind no transform, so they are always
    /// `"general"` (they attach anywhere) under the v1 contract.
    pub(crate) dimension: String,
    /// The authored `#[field]`s as editor field descriptors, in declaration
    /// order, each carrying its type and honest default.
    pub(crate) fields: Vec<FieldDescriptor>,
}

/// Extract the native behaviour manifest from a wired host-side registry.
///
/// Deterministic: behaviours are sorted by `(full_name, type_id)`, so the same
/// plugin set always yields byte-identical JSON (a stable file the editor and
/// version control can diff).
pub(crate) fn native_behavior_manifest(registry: &NativeScriptRegistry) -> NativeBehaviorManifest {
    let mut behaviors: Vec<NativeBehaviorEntry> = registry
        .iter()
        .map(|entry| {
            let full_name = entry.name().as_str().to_owned();
            let simple_name = full_name
                .rsplit("::")
                .next()
                .unwrap_or(full_name.as_str())
                .to_owned();

            // The default-field payload is the TOML of a `Default` instance; each
            // field's value under its key becomes that field descriptor's default.
            let defaults: toml::Table = entry.default_fields_toml().parse().unwrap_or_default();
            let fields = entry
                .fields()
                .iter()
                .map(|field| {
                    let default_value = defaults
                        .get(&field.name)
                        .map(|value| DescriptorValue(toml_value_to_json(value)));
                    FieldDescriptor {
                        name: field.name.clone(),
                        display_name: field.name.clone(),
                        ty: field_type_for(field.kind),
                        default_value,
                        attributes: Vec::new(),
                        visibility: FieldVisibility::default(),
                    }
                })
                .collect();

            NativeBehaviorEntry {
                full_name,
                name: simple_name,
                type_id: entry.type_id().0,
                callback_mask: entry.callback_mask().0,
                dimension: "general".to_owned(),
                fields,
            }
        })
        .collect();
    behaviors.sort_by(|a, b| {
        a.full_name
            .cmp(&b.full_name)
            .then(a.type_id.cmp(&b.type_id))
    });

    NativeBehaviorManifest {
        schema_version: NATIVE_BEHAVIOR_SCHEMA_V1,
        behaviors,
    }
}

/// Serialize the registry's native behaviour manifest and write it to
/// `<scripts_dir>/native_behavior_manifest.json`, creating `scripts_dir` if
/// needed. A no-op-shaped empty manifest (no scripts) is still written, so a
/// project that removed its last Rust script clears the stale attach list.
pub(crate) fn write_native_behavior_manifest(
    registry: &NativeScriptRegistry,
    scripts_dir: &Path,
) -> Result<(), String> {
    let manifest = native_behavior_manifest(registry);
    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|err| format!("failed to serialize native behaviour manifest: {err}"))?;
    std::fs::create_dir_all(scripts_dir).map_err(|err| {
        format!(
            "failed to create script-output dir {}: {err}",
            scripts_dir.display()
        )
    })?;
    let path = scripts_dir.join(NATIVE_BEHAVIOR_MANIFEST_FILE);
    std::fs::write(&path, json)
        .map_err(|err| format!("failed to write {}: {err}", path.display()))?;
    Ok(())
}

/// Map a Rust `#[field]`'s [`FieldKind`] onto the editor's [`FieldType`].
///
/// The editor's field vocabulary has no narrow integers or `char`, so the narrow
/// signed ints widen to `I32`, the narrow unsigned ints to `U32`, and `char`
/// authors as a `String` - matching the same widening the ABI documents. A
/// `NodeRef` is an entity reference (the editor's node picker); an `AssetRef` is
/// an asset reference with an unknown concrete asset type (the asset picker).
fn field_type_for(kind: FieldKind) -> FieldType {
    match kind {
        FieldKind::Bool => FieldType::Bool,
        FieldKind::I8 | FieldKind::I16 | FieldKind::I32 => FieldType::I32,
        FieldKind::I64 => FieldType::I64,
        FieldKind::U8 | FieldKind::U16 | FieldKind::U32 => FieldType::U32,
        FieldKind::U64 => FieldType::U64,
        FieldKind::F32 => FieldType::F32,
        FieldKind::F64 => FieldType::F64,
        FieldKind::Char | FieldKind::String => FieldType::String,
        FieldKind::Vec2 => FieldType::Vec2,
        FieldKind::Vec3 => FieldType::Vec3,
        FieldKind::Vec4 => FieldType::Vec4,
        FieldKind::Quat => FieldType::Quat,
        FieldKind::NodeRef => FieldType::EntityRef,
        FieldKind::AssetRef => FieldType::AssetRef { asset_type: None },
    }
}

/// Convert a TOML default value into the JSON a [`DescriptorValue`] wraps. The
/// two models line up field-for-field (bool/int/float/string/array/table); a
/// non-finite float or a TOML datetime - neither of which a `#[field]` default
/// ever produces - degrade to JSON null and a string respectively.
fn toml_value_to_json(value: &toml::Value) -> serde_json::Value {
    match value {
        toml::Value::String(text) => serde_json::Value::String(text.clone()),
        toml::Value::Integer(int) => serde_json::Value::Number((*int).into()),
        toml::Value::Float(float) => serde_json::Number::from_f64(*float)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        toml::Value::Boolean(boolean) => serde_json::Value::Bool(*boolean),
        toml::Value::Array(items) => {
            serde_json::Value::Array(items.iter().map(toml_value_to_json).collect())
        }
        toml::Value::Table(table) => serde_json::Value::Object(
            table
                .iter()
                .map(|(key, value)| (key.clone(), toml_value_to_json(value)))
                .collect(),
        ),
        toml::Value::Datetime(datetime) => serde_json::Value::String(datetime.to_string()),
    }
}

#[cfg(test)]
mod tests;
