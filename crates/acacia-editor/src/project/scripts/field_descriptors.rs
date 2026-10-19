use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_api_desc::ComponentDescriptor;
use acacia_api_manifest::DescriptorManifest;

use crate::state::{ConsoleLevel, EditorState, MANAGED_SCRIPT_KEY_PREFIX};

use super::{DESCRIPTOR_MANIFEST_FILE, EDITOR_SCRIPT_OUTPUT_DIR};

/// How the sibling `descriptor_manifest.json` load went. Tracked alongside the
/// harvested descriptors so the caller can emit one clear console message:
/// every non-`Loaded` state leaves scripts field-less in the inspector, and the
/// user deserves to know why. The status drives only the console, never the
/// descriptor map.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::project) enum DescriptorManifestStatus {
    /// The manifest was read and parsed. Scripts carry their descriptors.
    Loaded,
    /// No `descriptor_manifest.json` next to the behaviour manifest. Normal for a
    /// never-built project; only worth a console note when behaviours nonetheless
    /// exist.
    Absent,
    /// The file exists but could not be read, parsed, or validated.
    Broken(PathBuf, String),
}

pub(in crate::project) fn load_script_descriptors(
    project_dir: &Path,
) -> (
    HashMap<String, ComponentDescriptor>,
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
    let descriptors = match parse_validated_script_descriptors(&text) {
        Ok(descriptors) => descriptors,
        Err(reason) => {
            return (
                HashMap::new(),
                DescriptorManifestStatus::Broken(manifest_path, reason),
            );
        }
    };
    (descriptors, DescriptorManifestStatus::Loaded)
}

/// Parse the script descriptors out of a `descriptor_manifest.json` body, keyed
/// by script full name. Split from `load_script_descriptors` so it can be
/// exercised without a filesystem fixture. Invalid or non-V1 manifests produce
/// no descriptors.
#[cfg(test)]
pub(in crate::project) fn parse_script_descriptors(
    text: &str,
) -> HashMap<String, ComponentDescriptor> {
    parse_validated_script_descriptors(text).unwrap_or_default()
}

fn parse_validated_script_descriptors(
    text: &str,
) -> Result<HashMap<String, ComponentDescriptor>, String> {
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
            .strip_prefix(MANAGED_SCRIPT_KEY_PREFIX)
            .map(str::to_owned)
        else {
            continue;
        };
        by_full_name.insert(full_name, descriptor);
    }
    Ok(by_full_name)
}

pub(in crate::project) fn report_descriptor_manifest_status(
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
pub(in crate::project) fn descriptor_status_console(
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
