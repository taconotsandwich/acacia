use std::collections::{BTreeMap, HashSet};
use std::num::{NonZeroU32, NonZeroU64};

use acacia_scripting_core::field_map::{
    element_fixed_size, DynamicFieldEntry, FieldMapResource, FIELD_TAG_REFERENCE_RID,
};
use acacia_scripting_core::script_packet::{
    DeterministicFieldIds, FieldStorage as PacketFieldStorage,
};
use acacia_scripting_core::{ScriptTypeId, ScriptTypeMap};

use super::super::schema::{ScriptReplicationSchema, ScriptSchemaRow};
use super::super::wire::ReplicatedTypeId;
use super::error::{nonzero_u64, ScriptReplicationError};
use super::requirements::{compile_required_compositions, required_composition_node};
use super::MAX_SCRIPT_FIELDS_PER_SNAPSHOT;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ReplicatedRecordId {
    Native(NonZeroU64),
    Script(NonZeroU64),
}

impl ReplicatedRecordId {
    pub fn native(type_id: ReplicatedTypeId) -> Result<Self, ScriptReplicationError> {
        NonZeroU64::new(type_id.raw()).map(Self::Native).ok_or(
            ScriptReplicationError::ZeroIdentity {
                field: "native record type ID",
            },
        )
    }

    pub fn script(script_type_id: u64) -> Result<Self, ScriptReplicationError> {
        NonZeroU64::new(script_type_id).map(Self::Script).ok_or(
            ScriptReplicationError::ZeroIdentity {
                field: "script record type ID",
            },
        )
    }

    pub const fn value(self) -> u64 {
        match self {
            Self::Native(value) | Self::Script(value) => value.get(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u8)]
pub enum ScriptFieldStorage {
    Fixed = 0,
    Dynamic = 1,
}

impl ScriptFieldStorage {
    pub(super) const fn from_wire(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Fixed),
            1 => Some(Self::Dynamic),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptFieldSchema {
    pub(super) field_id: NonZeroU32,
    pub(super) canonical_name: String,
    pub(super) storage: ScriptFieldStorage,
    pub(super) predict: bool,
    pub(super) contains_reference_ordinals: bool,
    pub(super) fixed_offset: Option<usize>,
    pub(super) fixed_size: Option<usize>,
    pub(super) dynamic_entry: Option<DynamicFieldEntry>,
}

impl ScriptFieldSchema {
    pub const fn field_id(&self) -> NonZeroU32 {
        self.field_id
    }

    pub fn canonical_name(&self) -> &str {
        &self.canonical_name
    }

    pub const fn storage(&self) -> ScriptFieldStorage {
        self.storage
    }

    pub const fn predict(&self) -> bool {
        self.predict
    }

    pub const fn contains_reference_ordinals(&self) -> bool {
        self.contains_reference_ordinals
    }

    pub const fn fixed_offset(&self) -> Option<usize> {
        self.fixed_offset
    }

    pub const fn fixed_size(&self) -> Option<usize> {
        self.fixed_size
    }

    pub const fn dynamic_entry(&self) -> Option<&DynamicFieldEntry> {
        self.dynamic_entry.as_ref()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptRecordSchema {
    pub(super) script_type_id: NonZeroU64,
    pub(super) layout_id: NonZeroU64,
    pub(super) network_schema_id: NonZeroU64,
    pub(super) fixed_blob_size: usize,
    pub(super) fields: Vec<ScriptFieldSchema>,
}

impl ScriptRecordSchema {
    pub const fn script_type_id(&self) -> NonZeroU64 {
        self.script_type_id
    }

    pub const fn layout_id(&self) -> NonZeroU64 {
        self.layout_id
    }

    pub const fn network_schema_id(&self) -> NonZeroU64 {
        self.network_schema_id
    }

    pub const fn fixed_blob_size(&self) -> usize {
        self.fixed_blob_size
    }

    pub fn fields(&self) -> &[ScriptFieldSchema] {
        &self.fields
    }

    pub fn field(&self, field_id: NonZeroU32) -> Option<&ScriptFieldSchema> {
        self.fields
            .binary_search_by_key(&field_id, ScriptFieldSchema::field_id)
            .ok()
            .map(|index| &self.fields[index])
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptReplicationCatalog {
    pub(super) registration_revision: u64,
    pub(super) schema: ScriptReplicationSchema,
    pub(super) records: BTreeMap<u64, ScriptRecordSchema>,
    pub(super) replicated_requirements: BTreeMap<u64, Vec<u64>>,
}

impl ScriptReplicationCatalog {
    pub const fn registration_revision(&self) -> u64 {
        self.registration_revision
    }

    pub const fn schema(&self) -> &ScriptReplicationSchema {
        &self.schema
    }

    pub fn record(&self, script_type_id: u64) -> Option<&ScriptRecordSchema> {
        self.records.get(&script_type_id)
    }

    pub fn records(&self) -> impl ExactSizeIterator<Item = &ScriptRecordSchema> {
        self.records.values()
    }

    pub(crate) fn replicated_requirements(&self, script_type_id: u64) -> &[u64] {
        self.replicated_requirements
            .get(&script_type_id)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}

pub fn discover_script_replication_catalog(
    field_map: &FieldMapResource,
    script_types: &ScriptTypeMap,
) -> Result<ScriptReplicationCatalog, ScriptReplicationError> {
    let mut runtime_ids = HashSet::with_capacity(script_types.len());
    for script_type_id in script_types.iter_script_types().copied() {
        if script_type_id.0 == 0 {
            return Err(ScriptReplicationError::ZeroIdentity {
                field: "runtime script type ID",
            });
        }
        if !runtime_ids.insert(script_type_id.0) {
            return Err(ScriptReplicationError::DuplicateRuntimeScript {
                script_type_id: script_type_id.0,
            });
        }
    }

    let mut metadata_ids = HashSet::with_capacity(field_map.script_types().len());
    let mut validated_metadata = BTreeMap::new();
    let mut replicated_roots = Vec::new();
    for entry in field_map.script_types() {
        if entry.type_id == 0 {
            return Err(ScriptReplicationError::ZeroIdentity {
                field: "field-map script type ID",
            });
        }
        if !metadata_ids.insert(entry.type_id) {
            return Err(ScriptReplicationError::DuplicateMetadataScript {
                script_type_id: entry.type_id,
            });
        }
        let runtime = script_types
            .active_info(ScriptTypeId(entry.type_id))
            .ok_or(ScriptReplicationError::MissingRuntimeScript {
                script_type_id: entry.type_id,
            })?;
        let canonical_layout = field_map
            .script_packet_layout_id(entry.type_id)
            .map_err(ScriptReplicationError::InvalidMetadata)?;
        let canonical_network_schema = field_map
            .script_network_schema_id(entry.type_id)
            .map_err(ScriptReplicationError::InvalidMetadata)?;
        if runtime.layout_fingerprint != canonical_layout {
            return Err(ScriptReplicationError::LayoutMismatch {
                script_type_id: entry.type_id,
                metadata: canonical_layout,
                runtime: runtime.layout_fingerprint,
            });
        }
        validated_metadata.insert(entry.type_id, (canonical_layout, canonical_network_schema));
        if canonical_network_schema != 0 {
            replicated_roots.push(entry.type_id);
        }
    }

    for script_type_id in runtime_ids {
        if !metadata_ids.contains(&script_type_id) {
            return Err(ScriptReplicationError::MissingMetadataScript { script_type_id });
        }
    }
    if metadata_ids.len() != script_types.len() {
        return Err(ScriptReplicationError::RegistrationSetMismatch {
            metadata: metadata_ids.len(),
            runtime: script_types.len(),
        });
    }

    let composition_plan = compile_required_compositions(replicated_roots, |script_type_id| {
        let info = script_types
            .active_info(ScriptTypeId(script_type_id))
            .ok_or_else(|| {
                ScriptReplicationError::InvalidMetadata(format!(
                    "script requirement graph names unregistered type {script_type_id:#018x}"
                ))
            })?;
        let entry = field_map.get_by_id(script_type_id).ok_or_else(|| {
            ScriptReplicationError::InvalidMetadata(format!(
                "script requirement graph has no canonical metadata for type {script_type_id:#018x}"
            ))
        })?;
        if entry.type_id != script_type_id {
            return Err(ScriptReplicationError::InvalidMetadata(format!(
                "script requirement graph names historical alias {script_type_id:#018x} instead of canonical type {:#018x}",
                entry.type_id
            )));
        }
        let &(layout_id, network_schema_id) = validated_metadata
            .get(&script_type_id)
            .ok_or_else(|| {
                ScriptReplicationError::InvalidMetadata(format!(
                    "script requirement graph has no validated metadata for type {script_type_id:#018x}"
                ))
            })?;
        required_composition_node(
            entry,
            layout_id,
            network_schema_id,
            info.execution_order,
            info.disallow_multiple,
            info.required_components
                .iter()
                .map(|required| required.0)
                .collect(),
        )
    })?;

    let mut rows = Vec::new();
    let mut records = BTreeMap::new();
    for entry in field_map.script_types() {
        let &(canonical_layout, canonical_network_schema) = validated_metadata
            .get(&entry.type_id)
            .expect("validated metadata contains every field-map script type");
        if canonical_network_schema == 0 {
            continue;
        }

        let script_type_id = nonzero_u64(entry.type_id, "script type ID")?;
        let layout_id = nonzero_u64(canonical_layout, "script layout ID")?;
        let effective_network_schema =
            composition_plan.effective_schema_id(entry.type_id, canonical_network_schema)?;
        let network_schema_id = nonzero_u64(effective_network_schema, "script network schema ID")?;
        let deterministic_ids = field_map
            .script_packet_field_ids(entry.type_id)
            .map_err(ScriptReplicationError::InvalidMetadata)?;
        let fields = discover_fields(entry, deterministic_ids)?;
        if fields.is_empty() {
            return Err(ScriptReplicationError::InvalidMetadata(format!(
                "script type {:#018x} has a nonzero network schema ID but no replicated fields",
                entry.type_id
            )));
        }
        rows.push(ScriptSchemaRow::new(
            entry.type_id,
            canonical_layout,
            effective_network_schema,
        ));
        records.insert(
            entry.type_id,
            ScriptRecordSchema {
                script_type_id,
                layout_id,
                network_schema_id,
                fixed_blob_size: usize::try_from(entry.blob_size).map_err(|_| {
                    ScriptReplicationError::InvalidMetadata(format!(
                        "script type {:#018x} blob size does not fit usize",
                        entry.type_id
                    ))
                })?,
                fields,
            },
        );
    }

    let replicated_ids = records.keys().copied().collect::<HashSet<_>>();
    let mut replicated_requirements = BTreeMap::new();
    for script_type_id in records.keys().copied() {
        replicated_requirements.insert(
            script_type_id,
            composition_plan.replicated_dependencies(script_type_id, &replicated_ids)?,
        );
    }

    rows.sort_unstable_by_key(|row| row.script_type_id);
    let reference_schema_digest = field_map
        .reference_schema()
        .canonical_network_digest()
        .map_err(|error| ScriptReplicationError::InvalidMetadata(error.to_string()))?;
    let schema = ScriptReplicationSchema::try_new(rows, reference_schema_digest)?;
    Ok(ScriptReplicationCatalog {
        registration_revision: script_types.active_revision(),
        schema,
        records,
        replicated_requirements,
    })
}

fn discover_fields(
    entry: &acacia_scripting_core::field_map::FieldBlobEntry,
    deterministic_ids: &DeterministicFieldIds,
) -> Result<Vec<ScriptFieldSchema>, ScriptReplicationError> {
    let mut fields = Vec::new();
    for assignment in deterministic_ids.assignments() {
        let field_id = NonZeroU32::new(assignment.id).ok_or(
            ScriptReplicationError::InvalidMetadata(format!(
                "script type {:#018x} assigned reserved field ID zero",
                entry.type_id
            )),
        )?;
        match assignment.storage {
            PacketFieldStorage::Fixed => {
                let field = entry
                    .fields
                    .iter()
                    .find(|field| field.name == assignment.canonical_name)
                    .ok_or_else(|| {
                        ScriptReplicationError::InvalidMetadata(format!(
                            "script type {:#018x} has no fixed field {}",
                            entry.type_id, assignment.canonical_name
                        ))
                    })?;
                if !field.replication.replicated {
                    continue;
                }
                let size = element_fixed_size(field.type_tag).ok_or_else(|| {
                    ScriptReplicationError::InvalidMetadata(format!(
                        "script type {:#018x} replicated fixed field {} has unsupported tag {}",
                        entry.type_id, field.name, field.type_tag
                    ))
                })?;
                let offset = usize::from(field.ecs_offset);
                let end = offset.checked_add(size).ok_or_else(|| {
                    ScriptReplicationError::InvalidMetadata(format!(
                        "script type {:#018x} fixed field {} range overflows usize",
                        entry.type_id, field.name
                    ))
                })?;
                if end > entry.blob_size as usize {
                    return Err(ScriptReplicationError::InvalidMetadata(format!(
                        "script type {:#018x} fixed field {} ends at {}, past blob size {}",
                        entry.type_id, field.name, end, entry.blob_size
                    )));
                }
                fields.push(ScriptFieldSchema {
                    field_id,
                    canonical_name: field.name.clone(),
                    storage: ScriptFieldStorage::Fixed,
                    predict: field.replication.predict,
                    contains_reference_ordinals: field.type_tag == FIELD_TAG_REFERENCE_RID,
                    fixed_offset: Some(offset),
                    fixed_size: Some(size),
                    dynamic_entry: None,
                });
            }
            PacketFieldStorage::Dynamic => {
                let field = entry
                    .dynamic_fields
                    .iter()
                    .find(|field| field.name == assignment.canonical_name)
                    .ok_or_else(|| {
                        ScriptReplicationError::InvalidMetadata(format!(
                            "script type {:#018x} has no dynamic field {}",
                            entry.type_id, assignment.canonical_name
                        ))
                    })?;
                if !field.replication.replicated {
                    continue;
                }
                fields.push(ScriptFieldSchema {
                    field_id,
                    canonical_name: field.name.clone(),
                    storage: ScriptFieldStorage::Dynamic,
                    predict: field.replication.predict,
                    contains_reference_ordinals: field.contains_reference_rid(),
                    fixed_offset: None,
                    fixed_size: None,
                    dynamic_entry: Some(field.clone()),
                });
            }
        }
    }
    if fields.len() > MAX_SCRIPT_FIELDS_PER_SNAPSHOT {
        return Err(ScriptReplicationError::FieldCountLimit {
            actual: fields.len(),
        });
    }
    Ok(fields)
}
