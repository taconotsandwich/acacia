//! The ECS world resource that holds every loaded [`FieldBlobEntry`], indexed
//! both by type id and by script type name for the script-attach path.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::reference_table::{script_packet_layout_fingerprint, ReferenceSchema};
use crate::script_packet::revision::DeterministicFieldIds;

use super::container::parse_field_map;
use super::types::{
    FieldBlobEntry, FieldMapMetadata, ReferenceBinding, ReferenceContract, ReferenceContractId,
    ReferenceTypeEntry,
};
#[cfg(test)]
use super::types::{ReferenceFieldRole, SerializedTypeOwnerKind};

static NEXT_FIELD_MAP_INSTANCE_ID: AtomicU64 = AtomicU64::new(1);

fn mint_field_map_instance_id() -> u64 {
    NEXT_FIELD_MAP_INSTANCE_ID
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            current.checked_add(1)
        })
        .expect("field-map instance identity space exhausted")
}

/// World resource storing loaded field map data for all registered script types.
///
/// Populated during engine init by loading `field_map.bin`. Used by the script
/// attach logic to convert `PendingScriptFields` TOML data into field blobs.
pub struct FieldMapResource {
    instance_id: u64,
    /// Maps script type ID (xxHash64) to field blob entry.
    entries: HashMap<u64, FieldBlobEntry>,
    /// Maps historical type IDs to the canonical entry ID.
    alias_to_id: HashMap<u64, u64>,
    /// Maps script type name to type ID for name-based lookup.
    name_to_id: HashMap<String, u64>,
    /// True when names came from a validated behavior-manifest pair. Once
    /// sealed, runtime registration cannot rewrite or extend this table.
    canonical_names_sealed: bool,
    reference_types: BTreeMap<u64, ReferenceTypeEntry>,
    reference_alias_to_id: HashMap<u64, u64>,
    reference_name_to_id: HashMap<String, u64>,
    reference_contracts: Vec<ReferenceContract>,
    reference_bindings: Vec<ReferenceBinding>,
    reference_schema: Arc<ReferenceSchema>,
    script_packet_layout_ids: HashMap<u64, u64>,
    script_packet_fields: HashMap<u64, DeterministicFieldIds>,
    reference_packet_fields: HashMap<u64, DeterministicFieldIds>,
    script_metadata_error: Option<String>,
    reference_metadata_error: Option<String>,
    script_packet_metadata_error: Option<String>,
    script_packet_metadata_build_count: usize,
}

impl FieldMapResource {
    fn insert_script_entry(&mut self, entry: FieldBlobEntry) {
        let type_id = entry.type_id;
        if type_id == 0 {
            self.script_metadata_error
                .get_or_insert_with(|| "script metadata contains reserved type ID zero".to_owned());
        }
        if self.entries.contains_key(&type_id) {
            self.script_metadata_error.get_or_insert_with(|| {
                format!("script metadata repeats canonical type ID {type_id:#018x}")
            });
        }
        for alias in &entry.type_aliases {
            if *alias == 0 || *alias == type_id {
                self.script_metadata_error.get_or_insert_with(|| {
                    format!("script type {type_id:#018x} has invalid alias {alias:#018x}")
                });
            }
            if self.alias_to_id.insert(*alias, type_id).is_some() {
                self.script_metadata_error
                    .get_or_insert_with(|| format!("script metadata repeats alias {alias:#018x}"));
            }
        }
        self.entries.insert(type_id, entry);
    }

    fn validate_script_aliases(&mut self) {
        if let Some(type_id) = self
            .entries
            .keys()
            .find(|type_id| self.alias_to_id.contains_key(type_id))
            .copied()
        {
            self.script_metadata_error.get_or_insert_with(|| {
                format!("script canonical type ID {type_id:#018x} is also registered as an alias")
            });
        }
    }

    fn rebuild_script_packet_metadata(&mut self) {
        self.script_packet_metadata_build_count += 1;

        if let Some(error) = &self.script_metadata_error {
            self.script_packet_layout_ids.clear();
            self.script_packet_fields.clear();
            self.script_packet_metadata_error = Some(error.clone());
            return;
        }

        let mut layout_ids = HashMap::new();
        let mut packet_fields = HashMap::new();
        let mut signatures = HashMap::<u64, (u64, Vec<u8>)>::new();
        let result = (|| {
            for entry in self.entries.values() {
                if entry.layout_fingerprint == 0 {
                    return Err(format!(
                        "script type {:#018x} ships reserved zero packet layout fingerprint",
                        entry.type_id
                    ));
                }
                let (computed_layout_id, signature) = script_packet_layout_fingerprint(entry)?;
                if computed_layout_id != entry.layout_fingerprint {
                    return Err(format!(
                        "script type {:#018x} ships packet layout fingerprint {:#018x}, computed {computed_layout_id:#018x}",
                        entry.type_id, entry.layout_fingerprint
                    ));
                }
                let computed_network_schema_id = super::canonical_network_schema_id_with_contracts(
                    entry,
                    &self.reference_contracts,
                    &self.reference_bindings,
                )?;
                if computed_network_schema_id != entry.network_schema_id {
                    return Err(format!(
                        "script type {:#018x} ships network schema ID {:#018x}, computed {computed_network_schema_id:#018x}",
                        entry.type_id, entry.network_schema_id
                    ));
                }
                if let Some((previous_type_id, previous)) =
                    signatures.get(&entry.layout_fingerprint)
                {
                    if previous != &signature {
                        return Err(format!(
                            "script packet layouts {previous_type_id:#018x} and {:#018x} collide at {:#018x}",
                            entry.type_id, entry.layout_fingerprint
                        ));
                    }
                } else {
                    signatures.insert(entry.layout_fingerprint, (entry.type_id, signature));
                }
                let fields = DeterministicFieldIds::from_blob(entry)
                    .map_err(|error| format!("invalid packet field IDs: {error}"))?;
                layout_ids.insert(entry.type_id, entry.layout_fingerprint);
                packet_fields.insert(entry.type_id, fields);
            }
            Ok::<(), String>(())
        })();

        match result {
            Ok(()) => {
                self.script_packet_layout_ids = layout_ids;
                self.script_packet_fields = packet_fields;
                self.script_packet_metadata_error = None;
            }
            Err(error) => {
                self.script_packet_layout_ids.clear();
                self.script_packet_fields.clear();
                self.script_packet_metadata_error = Some(error);
            }
        }
    }

    fn rebuild_reference_packet_fields(&mut self) {
        if self.script_packet_metadata_error.is_some() {
            self.reference_packet_fields.clear();
            return;
        }
        let mut packet_fields = HashMap::new();
        for entry in self.reference_types.values() {
            match DeterministicFieldIds::from_blob(&entry.field_blob) {
                Ok(fields) => {
                    packet_fields.insert(entry.field_blob.type_id, fields);
                }
                Err(error) => {
                    self.script_packet_metadata_error =
                        Some(format!("invalid reference packet field IDs: {error}"));
                    self.reference_packet_fields.clear();
                    return;
                }
            }
        }
        self.reference_packet_fields = packet_fields;
    }

    /// Create an empty resource.
    pub fn new() -> Self {
        Self {
            instance_id: mint_field_map_instance_id(),
            entries: HashMap::new(),
            alias_to_id: HashMap::new(),
            name_to_id: HashMap::new(),
            canonical_names_sealed: false,
            reference_types: BTreeMap::new(),
            reference_alias_to_id: HashMap::new(),
            reference_name_to_id: HashMap::new(),
            reference_contracts: Vec::new(),
            reference_bindings: Vec::new(),
            reference_schema: Arc::new(ReferenceSchema::empty()),
            script_packet_layout_ids: HashMap::new(),
            script_packet_fields: HashMap::new(),
            reference_packet_fields: HashMap::new(),
            script_metadata_error: None,
            reference_metadata_error: None,
            script_packet_metadata_error: None,
            script_packet_metadata_build_count: 0,
        }
    }

    pub const fn instance_id(&self) -> u64 {
        self.instance_id
    }

    /// Create from a loaded field map.
    pub fn from_entries(entries: Vec<FieldBlobEntry>) -> Self {
        let mut res = Self::new();
        for entry in entries {
            res.insert_script_entry(entry);
        }
        res.validate_script_aliases();
        res.rebuild_script_packet_metadata();
        res.reference_schema = Arc::new(ReferenceSchema::from_field_map(&res));
        res
    }

    /// Create from a complete v8 field-map document.
    pub fn from_metadata(metadata: FieldMapMetadata) -> Self {
        let mut resource = Self::new();
        for entry in metadata.script_types {
            resource.insert_script_entry(entry);
        }
        resource.validate_script_aliases();
        resource.reference_contracts = metadata.reference_contracts;
        resource.reference_bindings = metadata.reference_bindings;
        for entry in metadata.reference_types {
            let type_id = entry.field_blob.type_id;
            if resource.reference_types.contains_key(&type_id) {
                resource.reference_metadata_error.get_or_insert_with(|| {
                    format!("reference metadata repeats canonical type ID {type_id:#018x}")
                });
            }
            for alias in &entry.field_blob.type_aliases {
                if *alias == 0 || *alias == type_id {
                    resource.reference_metadata_error.get_or_insert_with(|| {
                        format!("reference type {type_id:#018x} has invalid alias {alias:#018x}")
                    });
                }
                if resource
                    .reference_alias_to_id
                    .insert(*alias, type_id)
                    .is_some()
                {
                    resource.reference_metadata_error.get_or_insert_with(|| {
                        format!("reference metadata repeats alias {alias:#018x}")
                    });
                }
            }
            if resource
                .reference_name_to_id
                .insert(entry.full_name.clone(), type_id)
                .is_some()
            {
                resource.reference_metadata_error.get_or_insert_with(|| {
                    format!("reference metadata repeats full name {:?}", entry.full_name)
                });
            }
            resource.reference_types.insert(type_id, entry);
        }
        if let Some(type_id) = resource
            .reference_types
            .keys()
            .find(|type_id| resource.reference_alias_to_id.contains_key(type_id))
            .copied()
        {
            resource.reference_metadata_error.get_or_insert_with(|| {
                format!(
                    "reference canonical type ID {type_id:#018x} is also registered as an alias"
                )
            });
        }
        resource.rebuild_script_packet_metadata();
        resource.rebuild_reference_packet_fields();
        resource.reference_schema = Arc::new(ReferenceSchema::from_field_map(&resource));
        resource
    }

    /// Register a name -> type_id mapping. Called after script type registration
    /// so we can look up field entries by script name (as found in .acacia files).
    pub fn register_name(&mut self, name: String, type_id: u64) {
        if !self.canonical_names_sealed {
            self.name_to_id.insert(name, type_id);
        }
    }

    /// Validate one runtime registration against sealed paired metadata. An
    /// unsealed programmatic resource enforces the nonzero fingerprint invariant.
    pub fn validate_canonical_registration(
        &self,
        name: &str,
        type_id: u64,
        layout_fingerprint: u64,
    ) -> io::Result<()> {
        if layout_fingerprint == 0 {
            return Err(invalid_registration(format!(
                "runtime script {name:?} ({type_id:#018x}) uses reserved layout fingerprint zero"
            )));
        }
        if !self.canonical_names_sealed {
            return Ok(());
        }
        match self.name_to_id.get(name) {
            Some(expected_id) if *expected_id == type_id => {
                let expected_fingerprint = self
                    .entries
                    .get(expected_id)
                    .map(|entry| entry.layout_fingerprint)
                    .ok_or_else(|| {
                        invalid_registration(format!(
                            "paired metadata has no field-map entry for script {name:?} ({expected_id:#018x})"
                        ))
                    })?;
                if layout_fingerprint != expected_fingerprint {
                    return Err(invalid_registration(format!(
                        "runtime script {name:?} uses layout fingerprint {layout_fingerprint:#018x}, but paired metadata requires {expected_fingerprint:#018x}"
                    )));
                }
                Ok(())
            }
            Some(expected_id) => Err(invalid_registration(format!(
                "runtime script {name:?} uses type ID {type_id:#018x}, but paired metadata requires {expected_id:#018x}"
            ))),
            None => Err(invalid_registration(format!(
                "runtime script {name:?} is absent from the paired behavior manifest"
            ))),
        }
    }

    pub fn validate_reference_reload_compatibility(&self, next: &Self) -> Result<(), String> {
        if self.reference_contracts == next.reference_contracts
            && self.reference_bindings == next.reference_bindings
            && self.reference_types == next.reference_types
        {
            return Ok(());
        }

        for (type_id, active) in &self.reference_types {
            if let Some(reloaded) = next.reference_types.get(type_id) {
                if active.field_blob.layout_fingerprint != reloaded.field_blob.layout_fingerprint {
                    return Err(format!(
                        "reference type {type_id:#018x} changed its woven layout fingerprint during live reload ({:#018x} to {:#018x})",
                        active.field_blob.layout_fingerprint,
                        reloaded.field_blob.layout_fingerprint
                    ));
                }
            }
        }

        Err(
            "reference schema changed during live reload while existing reference tables retain the active schema"
                .to_owned(),
        )
    }

    /// Look up field blob entry by type ID.
    pub fn get_by_id(&self, type_id: u64) -> Option<&FieldBlobEntry> {
        self.entries.get(&type_id).or_else(|| {
            self.alias_to_id
                .get(&type_id)
                .and_then(|canonical| self.entries.get(canonical))
        })
    }

    pub fn script_packet_layout_id(&self, type_id: u64) -> Result<u64, String> {
        let entry = self
            .get_by_id(type_id)
            .ok_or_else(|| format!("unknown script type {type_id:#018x}"))?;
        if let Some(error) = &self.script_packet_metadata_error {
            return Err(error.clone());
        }
        self.script_packet_layout_ids
            .get(&entry.type_id)
            .copied()
            .ok_or_else(|| {
                format!(
                    "canonical script type {:#018x} has no packet layout",
                    entry.type_id
                )
            })
    }

    pub fn script_packet_field_ids(&self, type_id: u64) -> Result<&DeterministicFieldIds, String> {
        let entry = self
            .get_by_id(type_id)
            .ok_or_else(|| format!("unknown script type {type_id:#018x}"))?;
        if let Some(error) = &self.script_packet_metadata_error {
            return Err(error.clone());
        }
        self.script_packet_fields
            .get(&entry.type_id)
            .ok_or_else(|| {
                format!(
                    "canonical script type {:#018x} has no packet field IDs",
                    entry.type_id
                )
            })
    }

    pub fn script_network_schema_id(&self, type_id: u64) -> Result<u64, String> {
        let entry = self
            .get_by_id(type_id)
            .ok_or_else(|| format!("unknown script type {type_id:#018x}"))?;
        if let Some(error) = &self.script_packet_metadata_error {
            return Err(error.clone());
        }
        Ok(entry.network_schema_id)
    }

    pub fn reference_packet_field_ids(
        &self,
        type_id: u64,
    ) -> Result<&DeterministicFieldIds, String> {
        let entry = self
            .reference_type_by_id(type_id)
            .ok_or_else(|| format!("unknown reference type {type_id:#018x}"))?;
        if let Some(error) = &self.script_packet_metadata_error {
            return Err(error.clone());
        }
        self.reference_packet_fields
            .get(&entry.field_blob.type_id)
            .ok_or_else(|| {
                format!(
                    "canonical reference type {:#018x} has no packet field IDs",
                    entry.field_blob.type_id
                )
            })
    }

    #[cfg(test)]
    pub(crate) const fn script_packet_metadata_build_count(&self) -> usize {
        self.script_packet_metadata_build_count
    }

    /// Look up field blob entry by script type name.
    pub fn get_by_name(&self, name: &str) -> Option<&FieldBlobEntry> {
        self.name_to_id.get(name).and_then(|id| self.get_by_id(*id))
    }

    /// Resolve a concrete reference type by canonical or historical type ID.
    pub fn reference_type_by_id(&self, type_id: u64) -> Option<&ReferenceTypeEntry> {
        self.reference_types.get(&type_id).or_else(|| {
            self.reference_alias_to_id
                .get(&type_id)
                .and_then(|canonical| self.reference_types.get(canonical))
        })
    }

    /// Resolve a concrete reference type by canonical or historical FQN.
    pub fn reference_type_by_name(&self, full_name: &str) -> Option<&ReferenceTypeEntry> {
        if let Some(type_id) = self.reference_name_to_id.get(full_name) {
            return self.reference_type_by_id(*type_id);
        }
        let type_id = xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0);
        self.reference_type_by_id(type_id)
    }

    pub fn reference_types(&self) -> impl ExactSizeIterator<Item = &ReferenceTypeEntry> {
        self.reference_types.values()
    }

    pub fn script_types(&self) -> impl ExactSizeIterator<Item = &FieldBlobEntry> {
        self.entries.values()
    }

    pub(crate) fn reference_contracts(&self) -> impl ExactSizeIterator<Item = &ReferenceContract> {
        self.reference_contracts.iter()
    }

    pub(crate) fn reference_bindings(&self) -> &[ReferenceBinding] {
        &self.reference_bindings
    }

    pub(crate) fn reference_metadata_error(&self) -> Option<&str> {
        self.reference_metadata_error.as_deref()
    }

    pub(crate) fn script_metadata_error(&self) -> Option<&str> {
        self.script_metadata_error.as_deref()
    }

    pub fn reference_schema(&self) -> Arc<ReferenceSchema> {
        Arc::clone(&self.reference_schema)
    }

    pub(crate) fn reference_contract_by_id(
        &self,
        contract_id: ReferenceContractId,
    ) -> Option<&ReferenceContract> {
        self.reference_contracts.get(usize::from(contract_id.0))
    }

    /// Look up the contract for one fixed RID slot.
    #[cfg(test)]
    pub(crate) fn fixed_reference_contract(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: &str,
    ) -> Option<&ReferenceContract> {
        self.reference_binding_contract(
            owner_kind,
            owner_type_id,
            field_name,
            &ReferenceFieldRole::Fixed,
        )
    }

    #[cfg(test)]
    fn reference_binding_contract(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: &str,
        role: &ReferenceFieldRole,
    ) -> Option<&ReferenceContract> {
        let binding = self.reference_bindings.iter().find(|binding| {
            binding.owner_kind == owner_kind
                && binding.owner_type_id == owner_type_id
                && binding.field_name == field_name
                && &binding.role == role
        })?;
        self.reference_contracts
            .get(usize::from(binding.contract_id.0))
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

    /// Require manifest name/type rows to match the paired field map exactly.
    pub fn validate_canonical_registrations<'a>(
        &self,
        registrations: impl IntoIterator<Item = (&'a str, u64)>,
    ) -> io::Result<()> {
        let mut actual_names = HashMap::new();
        let mut actual_ids = HashMap::new();
        for (name, type_id) in registrations {
            if let Some(previous) = actual_names.insert(name, type_id) {
                return Err(invalid_registration(format!(
                    "manifest registers script name {name:?} more than once ({previous:#018x} and {type_id:#018x})"
                )));
            }
            if let Some(previous) = actual_ids.insert(type_id, name) {
                return Err(invalid_registration(format!(
                    "manifest registers script type ID {type_id:#018x} for both {previous:?} and {name:?}"
                )));
            }
        }

        if actual_names.len() != self.name_to_id.len() {
            return Err(invalid_registration(format!(
                "manifest registers {} canonical script types, but paired metadata contains {}",
                actual_names.len(),
                self.name_to_id.len()
            )));
        }
        for (name, expected_id) in &self.name_to_id {
            match actual_names.get(name.as_str()) {
                Some(actual_id) if actual_id == expected_id => {}
                Some(actual_id) => {
                    return Err(invalid_registration(format!(
                        "manifest script {name:?} uses type ID {actual_id:#018x}, but paired metadata requires {expected_id:#018x}"
                    )));
                }
                None => {
                    return Err(invalid_registration(format!(
                        "manifest is missing canonical script registration {name:?} ({expected_id:#018x})"
                    )));
                }
            }
        }
        Ok(())
    }

    /// Require one runtime registration set to match paired v8 names, type IDs,
    /// and shipped layout fingerprints exactly.
    pub fn validate_runtime_registrations<'a>(
        &self,
        registrations: impl IntoIterator<Item = (&'a str, u64, u64)>,
    ) -> io::Result<()> {
        let mut actual_names = HashMap::new();
        let mut actual_ids = HashMap::new();
        for (name, type_id, layout_fingerprint) in registrations {
            if layout_fingerprint == 0 {
                return Err(invalid_registration(format!(
                    "runtime script {name:?} ({type_id:#018x}) uses reserved layout fingerprint zero"
                )));
            }
            if let Some(previous) = actual_names.insert(name, (type_id, layout_fingerprint)) {
                return Err(invalid_registration(format!(
                    "runtime registers script name {name:?} more than once ({:#018x}/{:#018x} and {type_id:#018x}/{layout_fingerprint:#018x})",
                    previous.0, previous.1
                )));
            }
            if let Some(previous) = actual_ids.insert(type_id, (name, layout_fingerprint)) {
                return Err(invalid_registration(format!(
                    "runtime registers script type ID {type_id:#018x} for both {:?} ({:#018x}) and {name:?} ({layout_fingerprint:#018x})",
                    previous.0, previous.1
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
            let expected_fingerprint = self
                .entries
                .get(expected_id)
                .map(|entry| entry.layout_fingerprint)
                .ok_or_else(|| {
                    invalid_registration(format!(
                        "paired metadata has no field-map entry for script {name:?} ({expected_id:#018x})"
                    ))
                })?;
            match actual_names.get(name.as_str()) {
                Some((actual_id, actual_fingerprint)) if actual_id == expected_id => {
                    if *actual_fingerprint != expected_fingerprint {
                        return Err(invalid_registration(format!(
                            "runtime script {name:?} uses layout fingerprint {actual_fingerprint:#018x}, but paired metadata requires {expected_fingerprint:#018x}"
                        )));
                    }
                }
                Some((actual_id, _)) => {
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
    let metadata = parse_field_map(field_map_bytes)?;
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

    let field_ids = metadata
        .script_types
        .iter()
        .map(|entry| entry.type_id)
        .collect::<std::collections::HashSet<_>>();
    let field_alias_ids = metadata
        .script_types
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

    let mut resource = FieldMapResource::from_metadata(metadata);
    for (name, type_id) in registrations {
        resource.register_name(name, type_id);
    }
    resource.seal_canonical_names();
    Ok(resource)
}
