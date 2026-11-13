use std::path::Path;

use acacia_api_desc::ComponentDescriptor;
use serde::Deserialize;

use crate::state::{ConsoleLevel, ScriptBehaviorEntry, ScriptDimension};

use super::super::EditorProjectError;
use super::super::paths::display_relative;
use super::field_descriptors::{DescriptorManifestStatus, load_script_descriptors};
use super::{
    BEHAVIOR_MANIFEST_FILE, EDITOR_SCRIPT_OUTPUT_DIR, MANAGED_BEHAVIOR_SCHEMA_V1,
    NATIVE_BEHAVIOR_MANIFEST_FILE, NATIVE_BEHAVIOR_SCHEMA_V1, load_optional_script_field_map,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BehaviorManifestFile {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    behaviors: Vec<BehaviorManifestEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BehaviorManifestEntry {
    #[serde(rename = "fullName")]
    full_name: String,
    name: String,
    #[serde(rename = "typeId")]
    type_id: u64,
    #[serde(rename = "callbackMask")]
    callback_mask: u16,
    /// The script's node dimension, derived by the source generator from the C#
    /// base class and written as `"general"`/`"2d"`/`"3d"`.
    dimension: String,
    /// The script's former full names, from `[FormerlyNamed]`; omitted when it has none.
    #[serde(rename = "formerNames", default)]
    former_names: Vec<String>,
}

pub(in crate::project) fn load_script_behavior_manifest(
    project_dir: &Path,
) -> Result<(Vec<ScriptBehaviorEntry>, DescriptorManifestStatus), EditorProjectError> {
    let manifest_path = project_dir
        .join(EDITOR_SCRIPT_OUTPUT_DIR)
        .join(BEHAVIOR_MANIFEST_FILE);
    if !manifest_path.exists() {
        return Err(EditorProjectError::BehaviorManifestUnavailable(format!(
            "{}; run Build Scripts to generate compiled script discovery",
            display_relative(&manifest_path, project_dir)
        )));
    }
    let field_map = load_optional_script_field_map(project_dir)?.ok_or_else(|| {
        EditorProjectError::BehaviorManifestInvalid(format!(
            "compiled script metadata is missing beside {}",
            display_relative(&manifest_path, project_dir)
        ))
    })?;

    let text = std::fs::read_to_string(&manifest_path)?;
    let parsed: BehaviorManifestFile = serde_json::from_str(&text).map_err(|err| {
        EditorProjectError::BehaviorManifestInvalid(format!(
            "{}: {err}",
            display_relative(&manifest_path, project_dir)
        ))
    })?;
    // Accept only the v1 schema. New manifest shapes must define a new contract
    // in the editor and generator together.
    if parsed.schema_version != MANAGED_BEHAVIOR_SCHEMA_V1 {
        return Err(EditorProjectError::BehaviorManifestInvalid(format!(
            "{}: unsupported version {}; expected {MANAGED_BEHAVIOR_SCHEMA_V1}",
            display_relative(&manifest_path, project_dir),
            parsed.schema_version
        )));
    }
    field_map
        .validate_canonical_registrations(
            parsed
                .behaviors
                .iter()
                .map(|entry| (entry.full_name.as_str(), entry.type_id)),
        )
        .map_err(|error| {
            EditorProjectError::BehaviorManifestInvalid(format!(
                "{}: {error}",
                display_relative(&manifest_path, project_dir)
            ))
        })?;

    let (mut script_descriptors, descriptor_status) = load_script_descriptors(project_dir);

    let mut behaviors = Vec::with_capacity(parsed.behaviors.len());
    for entry in parsed.behaviors {
        let invalid = |reason: String| {
            EditorProjectError::BehaviorManifestInvalid(format!(
                "{}: behavior {} {reason}",
                display_relative(&manifest_path, project_dir),
                entry.full_name,
            ))
        };
        let Some(dimension) = ScriptDimension::from_wire_key(&entry.dimension) else {
            return Err(invalid(format!(
                "has unsupported dimension {:?}; expected general, 2d, or 3d",
                entry.dimension
            )));
        };
        let mut behavior = ScriptBehaviorEntry::managed(
            entry.full_name.as_str(),
            entry.name.as_str(),
            entry.type_id,
            entry.callback_mask,
            dimension,
        )
        .map_err(|error| invalid(format!("has no valid descriptor key: {error}")))?;
        if let Some(descriptor) = script_descriptors.remove(&entry.full_name) {
            behavior.descriptor = descriptor;
        }
        behavior.former_names = entry.former_names;
        behaviors.push(behavior);
    }
    behaviors.sort_by(|a, b| {
        a.full_name
            .cmp(&b.full_name)
            .then_with(|| a.type_id.cmp(&b.type_id))
    });
    behaviors.dedup_by(|a, b| a.full_name == b.full_name);
    Ok((behaviors, descriptor_status))
}

/// The editor's mirror of the native behaviour manifest
/// `acacia-editor-manifest` writes. Kept local; the two meet at this JSON
/// shape. Each behaviour embeds its whole descriptor inline, so there is no
/// sibling descriptor manifest to join.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeBehaviorManifestFile {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    behaviors: Vec<NativeBehaviorManifestEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeBehaviorManifestEntry {
    #[serde(rename = "fullName")]
    full_name: String,
    name: String,
    #[serde(rename = "typeId")]
    type_id: u64,
    #[serde(rename = "callbackMask")]
    callback_mask: u16,
    /// The script's former `<crate>::<Type>` names; omitted when it has none.
    #[serde(rename = "formerNames", default)]
    former_names: Vec<String>,
    descriptor: ComponentDescriptor,
}

/// Load the native (Rust) script behaviours from `native_behavior_manifest.json`,
/// if present.
///
/// Returns them as language-agnostic [`ScriptBehaviorEntry`]s - each already
/// carrying its inline descriptor - so Rust scripts ride the same attach / seed /
/// field-editor / write-back machinery the C# behaviours use. An absent manifest
/// is *not* an error: a project may carry no Rust scripts, and the manifest is
/// (re)written from the built plugin dylibs by the host, so it is simply "no
/// native scripts yet".
///
/// Reference (`NodeRef`/`AssetRef`) fields on native scripts author as inline
/// UUID strings in the node's script table - authored, seeded, and written back
/// through the ordinary field machinery - and deliberately stay out of the C#
/// serialized-reference graph (`node.refs`), which is field-map driven.
///
/// Unlike the C# loader this does no field-map validation - a Rust script's
/// fields are self-describing in the manifest (the derive baked them in), so
/// there is no separate compiled artifact to reconcile against.
pub(crate) fn load_native_script_behaviors(
    project_dir: &Path,
) -> Result<Vec<ScriptBehaviorEntry>, EditorProjectError> {
    let manifest_path = project_dir
        .join(EDITOR_SCRIPT_OUTPUT_DIR)
        .join(NATIVE_BEHAVIOR_MANIFEST_FILE);
    if !manifest_path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(&manifest_path)?;
    parse_native_script_behaviors(&text).map_err(|err| {
        EditorProjectError::BehaviorManifestInvalid(format!(
            "{}: {err}",
            display_relative(&manifest_path, project_dir)
        ))
    })
}

/// Parse native script behaviours out of a `native_behavior_manifest.json` body.
/// Split from [`load_native_script_behaviors`] so it can be exercised without a
/// filesystem fixture. Rejects an unsupported schema version or an invalid
/// descriptor rather than silently accepting a shape the editor cannot render.
pub(in crate::project) fn parse_native_script_behaviors(
    text: &str,
) -> Result<Vec<ScriptBehaviorEntry>, String> {
    let parsed: NativeBehaviorManifestFile =
        serde_json::from_str(text).map_err(|err| err.to_string())?;
    if parsed.schema_version != NATIVE_BEHAVIOR_SCHEMA_V1 {
        return Err(format!(
            "native behavior manifest: unsupported version {}; expected {NATIVE_BEHAVIOR_SCHEMA_V1}",
            parsed.schema_version
        ));
    }
    let mut behaviors = Vec::with_capacity(parsed.behaviors.len());
    for entry in parsed.behaviors {
        entry.descriptor.validate().map_err(|error| {
            format!(
                "native behavior {} has an invalid descriptor: {error}",
                entry.full_name
            )
        })?;
        behaviors.push(ScriptBehaviorEntry {
            full_name: entry.full_name,
            simple_name: entry.name,
            type_id: entry.type_id,
            callback_mask: entry.callback_mask,
            descriptor: entry.descriptor,
            former_names: entry.former_names,
        });
    }
    behaviors.sort_by(|a, b| {
        a.full_name
            .cmp(&b.full_name)
            .then_with(|| a.type_id.cmp(&b.type_id))
    });
    behaviors.dedup_by(|a, b| a.full_name == b.full_name);
    Ok(behaviors)
}

pub(in crate::project) fn script_manifest_console_level(
    project_has_scripts: bool,
    err: &EditorProjectError,
) -> ConsoleLevel {
    match err {
        EditorProjectError::BehaviorManifestUnavailable(_) => {
            if project_has_scripts {
                ConsoleLevel::Warn
            } else {
                ConsoleLevel::Info
            }
        }
        _ => ConsoleLevel::Error,
    }
}
