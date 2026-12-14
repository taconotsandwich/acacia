use std::io;
use std::path::Path;

use super::super::BEHAVIOR_MANIFEST_SCHEMA;
use super::super::container::parse_field_map;
use super::FieldMapResource;

pub(super) fn invalid_registration(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

impl Default for FieldMapResource {
    fn default() -> Self {
        Self::new()
    }
}

impl acacia_ecs::resource::Resource for FieldMapResource {}

/// Load the strict paired script metadata emitted into one scripts-native
/// directory. Both files are required and must describe exactly the same set of
/// canonical script type IDs, including zero-field behaviors.
pub fn load_named_field_map(scripts_dir: &Path) -> io::Result<FieldMapResource> {
    let field_map_path = scripts_dir.join("field_map.bin");
    if !field_map_path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("missing script field map: {}", field_map_path.display()),
        ));
    }
    let manifest_path = scripts_dir.join("behavior_manifest.json");
    if !manifest_path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("missing behavior manifest: {}", manifest_path.display()),
        ));
    }

    let field_map_bytes = std::fs::read(&field_map_path)?;
    let manifest_bytes = std::fs::read(&manifest_path)?;
    parse_named_field_map(&field_map_bytes, &manifest_bytes)
}

/// Parse and pair one field-map binary with its behavior manifest. The two
/// artifacts are accepted only when every canonical behavior FQN hashes to its
/// declared ID and their canonical ID sets match exactly.
pub fn parse_named_field_map(field_map_bytes: &[u8], behavior_manifest_bytes: &[u8]) -> io::Result<FieldMapResource> {
    let metadata = parse_field_map(field_map_bytes)?;
    let manifest: serde_json::Value = serde_json::from_slice(behavior_manifest_bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let root = manifest
        .as_object()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "behavior manifest root must be an object"))?;
    if root.len() != 2 || !root.contains_key("schemaVersion") || !root.contains_key("behaviors") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "behavior manifest root must contain exactly schemaVersion and behaviors",
        ));
    }
    if root.get("schemaVersion").and_then(serde_json::Value::as_u64) != Some(BEHAVIOR_MANIFEST_SCHEMA) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("behavior manifest schemaVersion must be {BEHAVIOR_MANIFEST_SCHEMA}"),
        ));
    }
    let behaviors = root
        .get("behaviors")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "behavior manifest behaviors must be an array",
            )
        })?;

    let field_ids = metadata
        .script_types
        .iter()
        .map(|entry| entry.type_id)
        .collect::<std::collections::HashSet<_>>();
    let mut names = std::collections::HashSet::with_capacity(behaviors.len());
    let mut manifest_ids = std::collections::HashSet::with_capacity(behaviors.len());
    let mut registrations = Vec::with_capacity(behaviors.len());
    let mut former_names = Vec::new();
    for behavior in behaviors {
        let behavior = behavior
            .as_object()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "behavior manifest entry must be an object"))?;
        let full_name = behavior
            .get("fullName")
            .and_then(serde_json::Value::as_str)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "behavior manifest entry requires a nonempty fullName",
                )
            })?;
        let type_id = behavior
            .get("typeId")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("behavior manifest entry {full_name:?} requires a u64 typeId"),
                )
            })?;
        let expected_type_id = xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0);
        if type_id != expected_type_id {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "behavior manifest entry {full_name:?} has typeId {type_id:#018x}, but its canonical xxHash64 ID is {expected_type_id:#018x}"
                ),
            ));
        }
        if !names.insert(full_name.to_owned()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("behavior manifest repeats fullName {full_name:?}"),
            ));
        }
        if !manifest_ids.insert(type_id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("behavior manifest repeats typeId {type_id:#018x}"),
            ));
        }
        if field_ids.contains(&type_id) {
            registrations.push((full_name.to_owned(), type_id));
        }
        for former in behavior_former_names(full_name, behavior)? {
            former_names.push((former, full_name.to_owned()));
        }
    }
    let mut claimed_former_names = std::collections::HashSet::with_capacity(former_names.len());
    for (former, current) in &former_names {
        if names.contains(former) || !claimed_former_names.insert(former) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "behavior manifest gives {current:?} the former name {former:?}, which another script already has or claims"
                ),
            ));
        }
    }
    if manifest_ids != field_ids {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "behavior manifest and field map contain different canonical type IDs",
        ));
    }

    let mut resource = FieldMapResource::from_metadata(metadata);
    for (name, type_id) in registrations {
        resource.register_name(name, type_id);
    }
    for (former, current) in former_names {
        resource.register_former_script_name(former, current);
    }
    resource.seal_canonical_names();
    Ok(resource)
}

/// The optional `formerNames` of one behavior manifest entry: a nonempty array
/// of nonempty names.
fn behavior_former_names(
    full_name: &str,
    behavior: &serde_json::Map<String, serde_json::Value>,
) -> io::Result<Vec<String>> {
    let Some(value) = behavior.get("formerNames") else {
        return Ok(Vec::new());
    };
    value
        .as_array()
        .filter(|names| !names.is_empty())
        .and_then(|names| {
            names
                .iter()
                .map(|name| name.as_str().filter(|name| !name.is_empty()).map(str::to_owned))
                .collect::<Option<Vec<_>>>()
        })
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("behavior manifest entry {full_name:?} formerNames must be a nonempty array of nonempty names"),
            )
        })
}
