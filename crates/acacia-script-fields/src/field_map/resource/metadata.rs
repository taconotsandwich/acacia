use std::collections::{BTreeMap, HashMap};
use std::io;
use std::sync::Arc;

use crate::field_map::field_ids::DeterministicFieldIds;
use crate::reference_table::{fingerprints::script_packet_layout_fingerprint, schema_types::ReferenceSchema};

use super::super::types::{FieldBlobEntry, FieldMapMetadata};
use super::loading::invalid_registration;
use super::lookup::FieldMapLookupError;
use super::{FieldMapResource, mint_field_map_instance_id};

impl FieldMapResource {
    fn insert_script_entry(&mut self, entry: FieldBlobEntry) {
        let type_id = entry.type_id;
        if type_id == 0 {
            self.script_metadata_error
                .get_or_insert_with(|| "script metadata contains reserved type ID zero".to_owned());
        }
        if self.entries.contains_key(&type_id) {
            self.script_metadata_error
                .get_or_insert_with(|| format!("script metadata repeats canonical type ID {type_id:#018x}"));
        }
        self.entries.insert(type_id, entry);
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
                let (computed_layout_id, signature) =
                    script_packet_layout_fingerprint(entry).map_err(|error| error.to_string())?;
                if computed_layout_id != entry.layout_fingerprint {
                    return Err(format!(
                        "script type {:#018x} ships packet layout fingerprint {:#018x}, computed {computed_layout_id:#018x}",
                        entry.type_id, entry.layout_fingerprint
                    ));
                }
                let computed_network_schema_id = super::super::reflection::canonical_network_schema_id_with_contracts(
                    entry,
                    &self.reference_contracts,
                    &self.reference_bindings,
                )
                .map_err(|error| error.to_string())?;
                if computed_network_schema_id != entry.network_schema_id {
                    return Err(format!(
                        "script type {:#018x} ships network schema ID {:#018x}, computed {computed_network_schema_id:#018x}",
                        entry.type_id, entry.network_schema_id
                    ));
                }
                if let Some((previous_type_id, previous)) = signatures.get(&entry.layout_fingerprint) {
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
                    self.script_packet_metadata_error = Some(format!("invalid reference packet field IDs: {error}"));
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
            name_to_id: HashMap::new(),
            former_script_names: HashMap::new(),
            canonical_names_sealed: false,
            reference_types: BTreeMap::new(),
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
        res.rebuild_script_packet_metadata();
        res.reference_schema = Arc::new(ReferenceSchema::from_field_map(&res));
        res
    }

    pub fn with_script_types(
        &self,
        entries: impl IntoIterator<Item = FieldBlobEntry>,
    ) -> Result<Self, FieldMapLookupError> {
        if let Some(error) = self
            .script_metadata_error
            .as_ref()
            .or(self.reference_metadata_error.as_ref())
            .or(self.script_packet_metadata_error.as_ref())
        {
            return Err(FieldMapLookupError::InvalidMetadata(error.clone()));
        }
        let mut scripts = self.script_types().cloned().collect::<Vec<_>>();
        scripts.extend(entries);
        Ok(Self::from_metadata(FieldMapMetadata {
            script_types: scripts,
            reference_types: self.reference_types().cloned().collect(),
            reference_contracts: self.reference_contracts.clone(),
            reference_bindings: self.reference_bindings.clone(),
        }))
    }

    /// Create from a complete field-map document.
    pub fn from_metadata(metadata: FieldMapMetadata) -> Self {
        let mut resource = Self::new();
        for entry in metadata.script_types {
            resource.insert_script_entry(entry);
        }
        resource.reference_contracts = metadata.reference_contracts;
        resource.reference_bindings = metadata.reference_bindings;
        for entry in metadata.reference_types {
            let type_id = entry.field_blob.type_id;
            if resource.reference_types.contains_key(&type_id) {
                resource
                    .reference_metadata_error
                    .get_or_insert_with(|| format!("reference metadata repeats canonical type ID {type_id:#018x}"));
            }
            if resource
                .reference_name_to_id
                .insert(entry.full_name.clone(), type_id)
                .is_some()
            {
                resource
                    .reference_metadata_error
                    .get_or_insert_with(|| format!("reference metadata repeats full name {:?}", entry.full_name));
            }
            resource.reference_types.insert(type_id, entry);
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

    /// Register `former` as a former name of the script named `current`, so
    /// [`Self::current_script_name`] resolves it. Ignored once the paired
    /// metadata sealed the names, like [`Self::register_name`].
    pub fn register_former_script_name(&mut self, former: String, current: String) {
        if !self.canonical_names_sealed {
            self.former_script_names.insert(former, current);
        }
    }

    /// Validate one runtime registration against sealed paired metadata. An
    /// unsealed programmatic resource enforces the nonzero fingerprint invariant.
    pub fn validate_canonical_registration(&self, name: &str, type_id: u64, layout_fingerprint: u64) -> io::Result<()> {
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
}
