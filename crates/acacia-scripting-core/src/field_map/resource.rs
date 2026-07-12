//! The ECS world resource that holds every loaded [`FieldBlobEntry`], indexed
//! both by type id and by script type name for the script-attach path.

use std::collections::HashMap;
use std::io;
use std::path::Path;

use super::container::parse_field_map;
use super::types::FieldBlobEntry;

/// World resource storing loaded field map data for all registered script types.
///
/// Populated during engine init by loading `field_map.bin`. Used by the script
/// attach logic to convert `PendingScriptFields` TOML data into field blobs.
pub struct FieldMapResource {
    /// Maps script type ID (xxHash64) to field blob entry.
    entries: HashMap<u64, FieldBlobEntry>,
    /// Maps historical type IDs to the canonical entry ID.
    alias_to_id: HashMap<u64, u64>,
    /// Maps script type name to type ID for name-based lookup.
    name_to_id: HashMap<String, u64>,
    /// True when names came from a validated behavior-manifest pair. Once
    /// sealed, runtime registration cannot rewrite or extend this table.
    canonical_names_sealed: bool,
}

impl FieldMapResource {
    /// Create an empty resource.
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            alias_to_id: HashMap::new(),
            name_to_id: HashMap::new(),
            canonical_names_sealed: false,
        }
    }

    /// Create from a loaded field map.
    pub fn from_entries(entries: Vec<FieldBlobEntry>) -> Self {
        let mut res = Self::new();
        for entry in entries {
            for alias in &entry.type_aliases {
                res.alias_to_id.insert(*alias, entry.type_id);
            }
            res.entries.insert(entry.type_id, entry);
        }
        res
    }

    /// Register a name -> type_id mapping. Called after script type registration
    /// so we can look up field entries by script name (as found in .acacia files).
    pub fn register_name(&mut self, name: String, type_id: u64) {
        if !self.canonical_names_sealed {
            self.name_to_id.insert(name, type_id);
        }
    }

    /// Validate one runtime registration against sealed paired metadata. Raw
    /// programmatic field maps have no manifest contract and accept registration
    /// names as before.
    pub fn validate_canonical_registration(&self, name: &str, type_id: u64) -> io::Result<()> {
        if !self.canonical_names_sealed {
            return Ok(());
        }
        match self.name_to_id.get(name) {
            Some(expected_id) if *expected_id == type_id => Ok(()),
            Some(expected_id) => Err(invalid_registration(format!(
                "runtime script {name:?} uses type ID {type_id:#018x}, but paired metadata requires {expected_id:#018x}"
            ))),
            None => Err(invalid_registration(format!(
                "runtime script {name:?} is absent from the paired behavior manifest"
            ))),
        }
    }

    /// Look up field blob entry by type ID.
    pub fn get_by_id(&self, type_id: u64) -> Option<&FieldBlobEntry> {
        self.entries.get(&type_id).or_else(|| {
            self.alias_to_id
                .get(&type_id)
                .and_then(|canonical| self.entries.get(canonical))
        })
    }

    /// Look up field blob entry by script type name.
    pub fn get_by_name(&self, name: &str) -> Option<&FieldBlobEntry> {
        self.name_to_id.get(name).and_then(|id| self.get_by_id(*id))
    }

    /// Resolve an authored script type name to the canonical name registered by
    /// the behavior manifest. Historical names are recognized only through the
    /// type-alias IDs carried by the field map.
    pub fn canonical_name_for_authored(&self, authored_name: &str) -> Option<&str> {
        if let Some((canonical_name, _)) = self.name_to_id.get_key_value(authored_name) {
            return Some(canonical_name.as_str());
        }

        let authored_id = xxhash_rust::xxh64::xxh64(authored_name.as_bytes(), 0);
        let canonical_id = self.alias_to_id.get(&authored_id)?;
        self.name_to_id
            .iter()
            .find_map(|(name, type_id)| (type_id == canonical_id).then_some(name.as_str()))
    }

    /// Require a runtime registration table to match the paired behavior
    /// manifest exactly. Canonical IDs must match literally; historical type
    /// aliases are not accepted as runtime registrations.
    pub fn validate_canonical_registrations<'a>(
        &self,
        registrations: impl IntoIterator<Item = (&'a str, u64)>,
    ) -> io::Result<()> {
        let mut actual_names = HashMap::new();
        let mut actual_ids = HashMap::new();
        for (name, type_id) in registrations {
            if let Some(previous) = actual_names.insert(name, type_id) {
                return Err(invalid_registration(format!(
                    "runtime registers script name {name:?} more than once ({previous:#018x} and {type_id:#018x})"
                )));
            }
            if let Some(previous) = actual_ids.insert(type_id, name) {
                return Err(invalid_registration(format!(
                    "runtime registers script type ID {type_id:#018x} for both {previous:?} and {name:?}"
                )));
            }
        }

        if actual_names.len() != self.name_to_id.len() {
            return Err(invalid_registration(format!(
                "runtime registers {} canonical script types, but paired metadata contains {}",
                actual_names.len(),
                self.name_to_id.len()
            )));
        }
        for (name, expected_id) in &self.name_to_id {
            match actual_names.get(name.as_str()) {
                Some(actual_id) if actual_id == expected_id => {}
                Some(actual_id) => {
                    return Err(invalid_registration(format!(
                        "runtime script {name:?} uses type ID {actual_id:#018x}, but paired metadata requires {expected_id:#018x}"
                    )));
                }
                None => {
                    return Err(invalid_registration(format!(
                        "runtime is missing canonical script registration {name:?} ({expected_id:#018x})"
                    )));
                }
            }
        }
        Ok(())
    }

    fn seal_canonical_names(&mut self) {
        self.canonical_names_sealed = true;
    }
}

fn invalid_registration(message: impl Into<String>) -> io::Error {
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
/// canonical script type IDs, including zero-field behaviors. Historical type
/// IDs are lookup-only and are not registered as authored script-table names.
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
/// declared ID and their canonical ID sets match exactly. Historical type IDs
/// remain lookup-only and cannot stand in for a canonical behavior entry.
pub fn parse_named_field_map(
    field_map_bytes: &[u8],
    behavior_manifest_bytes: &[u8],
) -> io::Result<FieldMapResource> {
    let entries = parse_field_map(field_map_bytes)?;
    let manifest: serde_json::Value = serde_json::from_slice(behavior_manifest_bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let root = manifest.as_object().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "behavior manifest root must be an object",
        )
    })?;
    if root.len() != 2 || !root.contains_key("schemaVersion") || !root.contains_key("behaviors") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "behavior manifest root must contain exactly schemaVersion and behaviors",
        ));
    }
    if root
        .get("schemaVersion")
        .and_then(serde_json::Value::as_u64)
        != Some(1)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "behavior manifest schemaVersion must be 1",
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

    let field_ids = entries
        .iter()
        .map(|entry| entry.type_id)
        .collect::<std::collections::HashSet<_>>();
    let field_alias_ids = entries
        .iter()
        .flat_map(|entry| entry.type_aliases.iter().copied())
        .collect::<std::collections::HashSet<_>>();
    let mut names = std::collections::HashSet::with_capacity(behaviors.len());
    let mut manifest_ids = std::collections::HashSet::with_capacity(behaviors.len());
    let mut registrations = Vec::with_capacity(behaviors.len());
    for behavior in behaviors {
        let behavior = behavior.as_object().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "behavior manifest entry must be an object",
            )
        })?;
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
        } else if field_alias_ids.contains(&type_id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "manifest-only behavior {full_name:?} reuses historical field-map type ID {type_id:#018x}"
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

    let mut resource = FieldMapResource::from_entries(entries);
    for (name, type_id) in registrations {
        resource.register_name(name, type_id);
    }
    resource.seal_canonical_names();
    Ok(resource)
}
