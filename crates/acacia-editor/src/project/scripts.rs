use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_api_desc::FieldDescriptor;
use acacia_api_manifest::DescriptorManifest;
use acacia_import::ProjectImportService;
use acacia_node::{node_instance::OverrideDelta, normalize_node_file_script_fields, NodeFile};
use acacia_project::{manifest::ProjectManifest, scaffold};
use acacia_scripting_core::field_map::{load_named_field_map, FieldMapResource};
use serde::Deserialize;

use crate::state::{
    ConsoleLevel, EditorState, ScriptBehaviorEntry, ScriptDimension,
    SerializedReferenceEditorMetadata,
};

use super::paths::{display_relative, open_project_dir_from_state};
use super::{register_project_asset, write_directory_build_props_if_available, EditorProjectError};

pub(super) const EDITOR_SCRIPT_OUTPUT_DIR: &str = "build/editor/debug/scripts-native";
pub(super) const BEHAVIOR_MANIFEST_FILE: &str = "behavior_manifest.json";
/// The managed C# data-asset manifest, written by `Acacia.Weaver --metadata`
/// from the source generator's baked data schema.
pub const DATA_MANIFEST_FILE: &str = "data_manifest.json";
/// The managed data manifest schema the editor understands.
pub(crate) const DATA_MANIFEST_SCHEMA_V1: u32 = 1;
/// The native (Rust) script behaviour manifest, written by the runtime's
/// `native_play_plugins` load path beside the C# manifests.
/// Unlike the C# split of behaviour + descriptor manifests, this one file carries
/// each Rust script's behaviour row *and* its fields inline (each an
/// [`acacia_api_desc::FieldDescriptor`]), because a Rust script's field metadata
/// is already baked into the plugin by the derive - there is nothing to split.
pub(super) const NATIVE_BEHAVIOR_MANIFEST_FILE: &str = "native_behavior_manifest.json";
/// The native manifest schema the editor understands. Mirrors the runtime's
/// `NATIVE_BEHAVIOR_SCHEMA_V1`; a new shape must define a new contract.
const NATIVE_BEHAVIOR_SCHEMA_V1: u32 = 1;
/// The native (Rust) data-asset manifest, written by the editor runtime from
/// the data registries exposed by loaded project plugins.
pub(crate) const NATIVE_DATA_MANIFEST_FILE: &str = "native_data_manifest.json";
/// The native data manifest schema the editor understands. Mirrors the editor
/// runtime writer's schema pin; a new shape must define a new contract.
pub(crate) const NATIVE_DATA_MANIFEST_SCHEMA_V1: u32 = 1;
const MANAGED_BEHAVIOR_SCHEMA_V1: u32 = 1;
/// Sibling of `behavior_manifest.json` in the scripts-native output, written by
/// `Acacia.Weaver --metadata` from the generator's baked `GeneratedDescriptorManifest`. Holds
/// the full typed `FieldDescriptor` set per script (keyed by `script://`), which
/// the inspector renders and attach seeds from. `behavior_manifest.json` itself
/// carries no fields, so this is the script-field source of truth.
pub(super) const DESCRIPTOR_MANIFEST_FILE: &str = "descriptor_manifest.json";
/// The descriptor key prefix the source generator stamps on every script
/// descriptor (`script://GameAssembly/<FullyQualifiedName>`). Used to recover a
/// script's full name from its descriptor so fields attach to the matching
/// behaviour entry.
const SCRIPT_DESCRIPTOR_KEY_PREFIX: &str = "script://GameAssembly/";

pub(super) fn load_optional_script_field_map(
    project_dir: &Path,
) -> Result<Option<FieldMapResource>, EditorProjectError> {
    let scripts_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
    if !scripts_dir.join("field_map.bin").exists()
        && !scripts_dir.join(BEHAVIOR_MANIFEST_FILE).exists()
    {
        return Ok(None);
    }
    load_named_field_map(&scripts_dir).map(Some).map_err(|err| {
        EditorProjectError::BehaviorManifestInvalid(format!(
            "compiled script metadata in {}: {err}",
            scripts_dir.display()
        ))
    })
}

pub(super) fn load_reference_editor_metadata(
    project_dir: &Path,
) -> Result<SerializedReferenceEditorMetadata, EditorProjectError> {
    let Some(field_map) = load_optional_script_field_map(project_dir)? else {
        return Ok(reference_editor_metadata_from_field_map(
            &FieldMapResource::new(),
        ));
    };
    Ok(reference_editor_metadata_from_field_map(&field_map))
}

pub(super) fn reference_editor_metadata_from_field_map(
    field_map: &FieldMapResource,
) -> SerializedReferenceEditorMetadata {
    SerializedReferenceEditorMetadata::from_field_map(field_map)
}

pub(super) fn canonicalize_node_file_script_fields(
    project_dir: &Path,
    node_file: &mut NodeFile,
) -> Result<(), EditorProjectError> {
    for node in &node_file.nodes {
        OverrideDelta::new(node.overrides.as_ref())?;
    }
    let Some(field_map) = load_optional_script_field_map(project_dir)? else {
        return Ok(());
    };
    normalize_node_file_script_fields(node_file, &field_map)?;
    Ok(())
}

pub fn create_project_script_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    script_name: &str,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let manifest = ProjectManifest::load(&project_dir)?;
    let class_name = normalize_script_class_name(script_name)?;
    require_csharp_scripting_package(&manifest)?;
    scaffold::ensure_csproj(&project_dir, &manifest.project.name)?;
    write_directory_build_props_if_available(&project_dir)?;
    let namespace = project_script_namespace(&manifest.project.name);
    let script_path = project_dir
        .join("assets/scripts")
        .join(format!("{class_name}.cs"));
    if script_path.exists() {
        return Err(EditorProjectError::ScriptExists(
            script_path.display().to_string(),
        ));
    }

    std::fs::write(&script_path, script_template(&namespace, &class_name))?;
    if let Err(err) =
        register_project_asset(service, state, &format!("assets/scripts/{class_name}.cs"))
    {
        let _ = std::fs::remove_file(&script_path);
        return Err(err);
    }
    state.report_info(format!("Created C# script {class_name}."), "scripting");
    state.mark_scripts_dirty();
    Ok(())
}

/// What the editor reports when a project has no C# scripting to build.
pub const NO_SCRIPT_BUILD_MESSAGE: &str =
    "C# scripting is not enabled for this project; there is nothing to build.";

/// Whether the project at `project_path` builds C# scripts at all.
///
/// Script building belongs to the `acacia-script-cs` package, so a project that
/// does not enable it has nothing to build and must never be asked to. `Err` is
/// reserved for a manifest that cannot be read or resolved; the build path
/// reports that failure on its own.
pub fn project_builds_scripts(project_path: &Path) -> Result<bool, EditorProjectError> {
    let manifest = ProjectManifest::load(project_path)?;
    Ok(manifest
        .resolve_engine_packages()?
        .contains("acacia-script-cs"))
}

pub(super) fn require_csharp_scripting_package(
    manifest: &ProjectManifest,
) -> Result<(), EditorProjectError> {
    if manifest
        .resolve_engine_packages()?
        .contains("acacia-script-cs")
    {
        Ok(())
    } else {
        Err(EditorProjectError::EnginePackageDisabled(
            "acacia-script-cs",
        ))
    }
}

pub(super) fn normalize_script_class_name(value: &str) -> Result<String, EditorProjectError> {
    let value = value.trim();
    let value = value.strip_suffix(".cs").unwrap_or(value);
    if !is_valid_csharp_identifier(value) {
        return Err(EditorProjectError::InvalidScriptName(value.to_string()));
    }
    Ok(value.to_string())
}

fn is_valid_csharp_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first == '_' || first.is_ascii_alphabetic()) {
        return false;
    }
    chars.all(|value| value == '_' || value.is_ascii_alphanumeric()) && !is_csharp_keyword(value)
}

pub(super) fn project_script_namespace(project_name: &str) -> String {
    scaffold::csharp_project_namespace(project_name)
}

pub(super) fn script_template(namespace: &str, class_name: &str) -> String {
    format!(
        r#"using Acacia.Engine;

namespace {namespace}.Scripts;

public class {class_name} : AcaciaScript, IStart, IUpdate
{{
    public void Start()
    {{
    }}

    public void Update()
    {{
    }}
}}
"#
    )
}

fn is_csharp_keyword(value: &str) -> bool {
    matches!(
        value,
        "abstract"
            | "as"
            | "base"
            | "bool"
            | "break"
            | "byte"
            | "case"
            | "catch"
            | "char"
            | "checked"
            | "class"
            | "const"
            | "continue"
            | "decimal"
            | "default"
            | "delegate"
            | "do"
            | "double"
            | "else"
            | "enum"
            | "event"
            | "explicit"
            | "extern"
            | "false"
            | "finally"
            | "fixed"
            | "float"
            | "for"
            | "foreach"
            | "goto"
            | "if"
            | "implicit"
            | "in"
            | "int"
            | "interface"
            | "internal"
            | "is"
            | "lock"
            | "long"
            | "namespace"
            | "new"
            | "null"
            | "object"
            | "operator"
            | "out"
            | "override"
            | "params"
            | "private"
            | "protected"
            | "public"
            | "readonly"
            | "ref"
            | "return"
            | "sbyte"
            | "sealed"
            | "short"
            | "sizeof"
            | "stackalloc"
            | "static"
            | "string"
            | "struct"
            | "switch"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typeof"
            | "uint"
            | "ulong"
            | "unchecked"
            | "unsafe"
            | "ushort"
            | "using"
            | "virtual"
            | "void"
            | "volatile"
            | "while"
    )
}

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
}

pub(super) fn load_script_behavior_manifest(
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
            "{}: unsupported schema version {}; expected v1",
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

    let (mut script_fields, descriptor_status) = load_script_field_descriptors(project_dir);

    let mut behaviors = Vec::with_capacity(parsed.behaviors.len());
    for entry in parsed.behaviors {
        let Some(dimension) = ScriptDimension::from_wire_key(&entry.dimension) else {
            return Err(EditorProjectError::BehaviorManifestInvalid(format!(
                "{}: behavior {} has unsupported dimension {:?}; expected general, 2d, or 3d",
                display_relative(&manifest_path, project_dir),
                entry.full_name,
                entry.dimension
            )));
        };
        behaviors.push(ScriptBehaviorEntry {
            fields: script_fields.remove(&entry.full_name).unwrap_or_default(),
            full_name: entry.full_name,
            simple_name: entry.name,
            type_id: entry.type_id,
            callback_mask: entry.callback_mask,
            dimension,
        });
    }
    behaviors.sort_by(|a, b| {
        a.full_name
            .cmp(&b.full_name)
            .then_with(|| a.type_id.cmp(&b.type_id))
    });
    behaviors.dedup_by(|a, b| a.full_name == b.full_name);
    Ok((behaviors, descriptor_status))
}

/// The editor's mirror of the runtime's native behaviour manifest. Kept local
/// (the editor must not depend on `acacia-runtime`); the two meet at this JSON
/// shape. Each behaviour embeds its fields inline, so there is no sibling
/// descriptor manifest to join.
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
    dimension: String,
    #[serde(default)]
    fields: Vec<FieldDescriptor>,
}

/// Load the native (Rust) script behaviours from `native_behavior_manifest.json`,
/// if present.
///
/// Returns them as language-agnostic [`ScriptBehaviorEntry`]s - each already
/// carrying its inline fields - so Rust scripts ride the same attach / seed /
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
/// filesystem fixture. Rejects an unsupported schema version or an unrecognized
/// dimension rather than silently accepting a shape the editor cannot render.
pub(super) fn parse_native_script_behaviors(
    text: &str,
) -> Result<Vec<ScriptBehaviorEntry>, String> {
    let parsed: NativeBehaviorManifestFile =
        serde_json::from_str(text).map_err(|err| err.to_string())?;
    if parsed.schema_version != NATIVE_BEHAVIOR_SCHEMA_V1 {
        return Err(format!(
            "unsupported native schema version {}; expected v1",
            parsed.schema_version
        ));
    }
    let mut behaviors = Vec::with_capacity(parsed.behaviors.len());
    for entry in parsed.behaviors {
        let Some(dimension) = ScriptDimension::from_wire_key(&entry.dimension) else {
            return Err(format!(
                "native behavior {} has unsupported dimension {:?}; expected general, 2d, or 3d",
                entry.full_name, entry.dimension
            ));
        };
        behaviors.push(ScriptBehaviorEntry {
            full_name: entry.full_name,
            simple_name: entry.name,
            type_id: entry.type_id,
            callback_mask: entry.callback_mask,
            dimension,
            fields: entry.fields,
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

/// How the sibling `descriptor_manifest.json` load went. Tracked alongside the
/// harvested fields so the caller can emit one clear console message: every
/// non-`Loaded` state leaves scripts field-less in the inspector, and the user
/// deserves to know why. The status drives only the console, never the field map.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum DescriptorManifestStatus {
    /// The manifest was read and parsed. Scripts carry their fields.
    Loaded,
    /// No `descriptor_manifest.json` next to the behaviour manifest. Normal for a
    /// never-built project; only worth a console note when behaviours nonetheless
    /// exist.
    Absent,
    /// The file exists but could not be read, parsed, or validated.
    Broken(PathBuf, String),
}

pub(super) fn load_script_field_descriptors(
    project_dir: &Path,
) -> (
    HashMap<String, Vec<FieldDescriptor>>,
    DescriptorManifestStatus,
) {
    let manifest_path = project_dir
        .join(EDITOR_SCRIPT_OUTPUT_DIR)
        .join(DESCRIPTOR_MANIFEST_FILE);
    if !manifest_path.exists() {
        return (HashMap::new(), DescriptorManifestStatus::Absent);
    }
    let text = match std::fs::read_to_string(&manifest_path) {
        Ok(text) => text,
        Err(error) => {
            return (
                HashMap::new(),
                DescriptorManifestStatus::Broken(manifest_path, format!("I/O error: {error}")),
            );
        }
    };
    let fields = match parse_validated_script_field_descriptors(&text) {
        Ok(fields) => fields,
        Err(reason) => {
            return (
                HashMap::new(),
                DescriptorManifestStatus::Broken(manifest_path, reason),
            );
        }
    };
    (fields, DescriptorManifestStatus::Loaded)
}

/// Parse the script field descriptors out of a `descriptor_manifest.json` body.
/// Split from `load_script_field_descriptors` so it can be exercised without a
/// filesystem fixture. Invalid or non-V1 manifests produce no fields.
#[cfg(test)]
pub(super) fn parse_script_field_descriptors(text: &str) -> HashMap<String, Vec<FieldDescriptor>> {
    parse_validated_script_field_descriptors(text).unwrap_or_default()
}

fn parse_validated_script_field_descriptors(
    text: &str,
) -> Result<HashMap<String, Vec<FieldDescriptor>>, String> {
    let manifest = serde_json::from_str::<DescriptorManifest>(text)
        .map_err(|error| format!("parse error: {error}"))?;
    manifest
        .validate()
        .map_err(|error| format!("validation error: {error}"))?;
    let mut by_full_name = HashMap::new();
    for descriptor in manifest.components {
        let Some(full_name) = descriptor
            .key
            .as_str()
            .strip_prefix(SCRIPT_DESCRIPTOR_KEY_PREFIX)
        else {
            continue;
        };
        by_full_name.insert(full_name.to_string(), descriptor.fields);
    }
    Ok(by_full_name)
}

pub(super) fn script_manifest_console_level(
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

pub(super) fn report_descriptor_manifest_status(
    state: &mut EditorState,
    status: &DescriptorManifestStatus,
    has_behaviors: bool,
) {
    if let Some((level, message)) = descriptor_status_console(status, has_behaviors) {
        match level {
            ConsoleLevel::Warn => state.report_warn(message, "scripting"),
            ConsoleLevel::Error => {
                state.report_error_once("descriptor-manifest-broken", message, "scripting")
            }
            ConsoleLevel::Info => state.report_info(message, "scripting"),
        }
    }
}

/// Map a descriptor-manifest status to the console line and severity the user
/// should see, or `None` when nothing is worth reporting.
pub(super) fn descriptor_status_console(
    status: &DescriptorManifestStatus,
    has_behaviors: bool,
) -> Option<(ConsoleLevel, String)> {
    match status {
        DescriptorManifestStatus::Loaded => None,
        DescriptorManifestStatus::Absent => has_behaviors.then(|| {
            (
                ConsoleLevel::Warn,
                "script field descriptors (descriptor_manifest.json) were not found; scripts \
                 will show no editable fields in the inspector. Run Build Scripts to regenerate \
                 them."
                    .to_string(),
            )
        }),
        DescriptorManifestStatus::Broken(path, reason) => Some((
            ConsoleLevel::Error,
            format!(
                "script field descriptors at {} could not be loaded: {reason}; scripts will show \
                 no editable fields in the inspector. Run Build Scripts to regenerate them.",
                path.display(),
            ),
        )),
    }
}
