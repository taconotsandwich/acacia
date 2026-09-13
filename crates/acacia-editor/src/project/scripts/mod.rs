use std::path::Path;

use acacia_node::{node_instance::OverrideDelta, normalize_node_file_script_fields, NodeFile};
use acacia_scripting_core::field_map::{load_named_field_map, FieldMapResource};

use crate::state::SerializedReferenceEditorMetadata;

use super::EditorProjectError;

mod authoring;
mod behavior_manifest;
mod field_descriptors;

#[cfg(test)]
pub(super) use authoring::project_script_namespace;
pub use authoring::{create_project_script_asset, project_builds_scripts, NO_SCRIPT_BUILD_MESSAGE};
pub(super) use authoring::{normalize_script_class_name, require_csharp_scripting_package};
pub(crate) use behavior_manifest::load_native_script_behaviors;
#[cfg(test)]
pub(super) use behavior_manifest::parse_native_script_behaviors;
pub(super) use behavior_manifest::{load_script_behavior_manifest, script_manifest_console_level};
pub(super) use field_descriptors::{descriptor_status_console, report_descriptor_manifest_status};
#[cfg(test)]
pub(super) use field_descriptors::{
    load_script_field_descriptors, parse_script_field_descriptors, DescriptorManifestStatus,
};

pub(super) const EDITOR_SCRIPT_OUTPUT_DIR: &str = "builds/editor/debug/scripts-native";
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
