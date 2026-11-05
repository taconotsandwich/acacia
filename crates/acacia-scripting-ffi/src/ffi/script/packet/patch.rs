use acacia_ecs::World;
use acacia_scripting_core::field_map::{
    DynamicFieldEntry, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldMapResource,
    element_fixed_size, validate_dynamic_field_payload,
};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::revision::{FieldStorage, ScriptStorageEpoch};
use acacia_scripting_core::script_packet::wire::{
    NonReferencePatch, OwnerKey, OwnerKind, OwnerRevisionRecord, PacketStatus, PacketView,
    PatchOwnerRecord, PatchResult, WireRange,
};
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{
    DynamicFieldValue, DynamicScriptFields, ManagedScriptStore, ScriptReferenceTable,
};

use super::decode::{PacketFailure, PacketResult, ResponseEncoder, validate_top_level};
use super::fetch::copy_fixed;
use super::owner::{
    ObservedOwnerRevisions, PreparedOwnerRevisionCommit, ScriptOwnerIdentity,
    ScriptPacketRevisionStore, entity_from_bits, validate_script_attachment,
};
use super::transaction::PreparedTransactionRegistry;

mod entry;
mod reference;

pub(super) use entry::handle;
use entry::{DecodedPatch, PatchOutcome};
use reference::patch_reference;

struct ScriptOwnerSnapshot {
    fixed: Vec<u8>,
    dynamic_versions: Vec<(u32, u64)>,
}

struct StagedScriptPatch {
    type_id: u64,
    fixed: Vec<u8>,
    fixed_changed: bool,
    dynamic: Option<DynamicScriptFields>,
    changed: bool,
    prepared: PreparedOwnerRevisionCommit,
    changed_field_ids: Vec<u32>,
    outcome: PatchOutcome,
}

// The read phases borrow FieldMapResource; each borrow ends before the next
// phase that needs `&mut World`.
fn patch_script(
    world: &mut World,
    request: PatchOwnerRecord,
    patches: &[DecodedPatch],
) -> PacketResult<PatchOutcome> {
    let snapshot = read_script_owner(world, request)?;
    let observed = observe_script_owner(world, request, &snapshot)?;
    let staged = stage_script_patch(world, request, patches, snapshot.fixed, observed)?;
    apply_script_patch(world, request, staged)
}

fn read_script_owner(
    world: &World,
    request: PatchOwnerRecord,
) -> PacketResult<ScriptOwnerSnapshot> {
    let entity = entity_from_bits(request.owner.entity_bits);
    if !world.is_alive(entity) {
        return Err(PacketFailure::new(
            PacketStatus::NotFound,
            "script owner entity is dead",
        ));
    }
    let field_map = world.resource::<FieldMapResource>();
    let (blob, field_ids) = script_metadata(&field_map, request.owner.concrete_type_id)?;
    let layout_id = field_map
        .script_packet_layout_id(request.owner.concrete_type_id)
        .map_err(|error| PacketFailure::new(PacketStatus::Internal, error))?;
    if request.owner.layout_id != layout_id {
        return Err(PacketFailure::new(
            PacketStatus::IdentityMismatch,
            "script packet layout identity changed",
        ));
    }
    let fixed_length = {
        let types = world.resource::<ScriptTypeMap>();
        let info = types
            .get(ScriptTypeId(request.owner.concrete_type_id))
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::NotFound, "script type is not registered")
            })?;
        info.field_blob_size
    };
    let script_type_id = ScriptTypeId(request.owner.concrete_type_id);
    let attached = world
        .get_resource::<ManagedScriptStore>()
        .is_some_and(|store| {
            store
                .get(entity, script_type_id)
                .is_some_and(|entry| entry.slot().gc_handle != 0)
        });
    if !attached {
        return Err(PacketFailure::new(
            PacketStatus::NotFound,
            "script is not attached",
        ));
    }
    if fixed_length != blob.blob_size as usize {
        return Err(PacketFailure::new(
            PacketStatus::Internal,
            "script blob registration disagrees with field metadata",
        ));
    }

    let fixed = copy_fixed(world, entity, script_type_id, fixed_length)?;

    let mut dynamic_versions = Vec::with_capacity(blob.dynamic_fields.len());
    for metadata in &blob.dynamic_fields {
        let field_id = field_ids.id_for_name(&metadata.name).ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::Internal,
                "dynamic metadata has no deterministic field ID",
            )
        })?;
        let source_version = world
            .get_resource::<ManagedScriptStore>()
            .map_or(0, |store| {
                store
                    .dynamic_fields(entity)
                    .and_then(|fields| fields.get(blob.type_id, &metadata.name))
                    .map_or(0, |value| value.version)
            });
        dynamic_versions.push((field_id, source_version));
    }
    Ok(ScriptOwnerSnapshot {
        fixed,
        dynamic_versions,
    })
}

fn observe_script_owner(
    world: &mut World,
    request: PatchOwnerRecord,
    snapshot: &ScriptOwnerSnapshot,
) -> PacketResult<ObservedOwnerRevisions> {
    let identity = ScriptOwnerIdentity::from(request.owner);
    let observed = world
        .resource_mut::<ScriptPacketRevisionStore>()
        .observe(
            identity,
            Some(snapshot.fixed.as_slice()),
            &snapshot.dynamic_versions,
        )
        .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    if observed.changed {
        super::advance_packet_mutation_epoch(world)
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    }
    if observed.owner_revision != request.expected_owner_revision {
        return Err(revision_conflict(
            "script owner revision changed before PATCH_NON_REFERENCE",
        ));
    }
    Ok(observed)
}

fn stage_script_patch(
    world: &World,
    request: PatchOwnerRecord,
    patches: &[DecodedPatch],
    mut fixed: Vec<u8>,
    observed: ObservedOwnerRevisions,
) -> PacketResult<StagedScriptPatch> {
    let field_map = world.resource::<FieldMapResource>();
    let (blob, field_ids) = script_metadata(&field_map, request.owner.concrete_type_id)?;
    let entity = entity_from_bits(request.owner.entity_bits);
    let script_type_id = ScriptTypeId(request.owner.concrete_type_id);
    let identity = ScriptOwnerIdentity::from(request.owner);
    let mut fixed_changed = false;
    let mut changed_field_ids = Vec::new();
    let mut dynamic_changes = Vec::<(u32, String, Vec<u8>, bool)>::new();
    for patch in patches {
        let assignment = assignment(field_ids, patch.wire.field_id)?;
        match assignment.storage {
            FieldStorage::Fixed => {
                if patch.wire.expected_field_revision != observed.fixed_revision {
                    return Err(revision_conflict(
                        "script fixed revision changed before patch",
                    ));
                }
                let metadata = blob
                    .fields
                    .iter()
                    .find(|field| field.name == assignment.canonical_name)
                    .ok_or_else(|| {
                        PacketFailure::new(PacketStatus::Internal, "fixed field metadata is absent")
                    })?;
                if metadata.type_tag == FIELD_TAG_REFERENCE_RID {
                    return Err(PacketFailure::new(
                        PacketStatus::InvalidPacket,
                        "PATCH_NON_REFERENCE cannot write a RID field",
                    ));
                }
                let width = element_fixed_size(metadata.type_tag).ok_or_else(|| {
                    PacketFailure::new(PacketStatus::Internal, "fixed field tag has no width")
                })?;
                if patch.value.len() != width {
                    return Err(PacketFailure::new(
                        PacketStatus::InvalidPacket,
                        "fixed patch byte length does not match its field width",
                    ));
                }
                let start = usize::from(metadata.ecs_offset);
                let end = start.checked_add(width).ok_or_else(|| {
                    PacketFailure::new(PacketStatus::Internal, "fixed field range overflow")
                })?;
                let target = fixed.get_mut(start..end).ok_or_else(|| {
                    PacketFailure::new(PacketStatus::Internal, "fixed field lies outside its blob")
                })?;
                if target != patch.value {
                    target.copy_from_slice(&patch.value);
                    fixed_changed = true;
                    changed_field_ids.push(patch.wire.field_id);
                }
            }
            FieldStorage::Dynamic => {
                let current_revision = world
                    .resource::<ScriptPacketRevisionStore>()
                    .field_revision(identity, patch.wire.field_id)
                    .ok_or_else(|| {
                        PacketFailure::new(PacketStatus::Internal, "dynamic revision is absent")
                    })?;
                if patch.wire.expected_field_revision != current_revision {
                    return Err(revision_conflict(
                        "script dynamic revision changed before patch",
                    ));
                }
                let metadata = dynamic_metadata(blob, &assignment.canonical_name)?;
                validate_dynamic_patch(metadata, &patch.value)?;
                let current = world
                    .get_resource::<ManagedScriptStore>()
                    .and_then(|store| {
                        store
                            .dynamic_fields(entity)
                            .and_then(|fields| fields.get(blob.type_id, &metadata.name))
                            .map(|value| value.bytes.clone())
                    })
                    .or_else(|| {
                        blob.dynamic_defaults
                            .iter()
                            .find(|default| default.name == metadata.name)
                            .map(|default| default.bytes.clone())
                    })
                    .ok_or_else(|| {
                        PacketFailure::new(
                            PacketStatus::Internal,
                            "script dynamic field has no authoritative value",
                        )
                    })?;
                let changed = current != patch.value;
                dynamic_changes.push((
                    patch.wire.field_id,
                    metadata.name.clone(),
                    patch.value.clone(),
                    changed,
                ));
            }
        }
    }

    let writes = dynamic_changes
        .iter()
        .filter(|(_, _, _, changed)| *changed)
        .map(|(_, name, bytes, _)| (name.clone(), DynamicFieldValue::binary(bytes.clone())))
        .collect::<Vec<_>>();
    let staged_dynamic = if writes.is_empty() {
        None
    } else {
        let mut fields = world
            .get_resource::<ManagedScriptStore>()
            .and_then(|store| {
                store
                    .dynamic_fields(entity)
                    .map(|fields| fields.clone_script(blob.type_id))
            })
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::Internal, "dynamic script storage is absent")
            })?;
        fields.set_batch(blob.type_id, writes);
        Some(fields)
    };
    let committed_dynamic = dynamic_changes
        .iter()
        .map(|(field_id, name, _, changed)| {
            let version = staged_dynamic.as_ref().map_or_else(
                || {
                    world
                        .get_resource::<ManagedScriptStore>()
                        .map_or(0, |store| {
                            store
                                .dynamic_fields(entity)
                                .and_then(|fields| fields.get(blob.type_id, name))
                                .map_or(0, |value| value.version)
                        })
                },
                |fields| {
                    fields
                        .get(blob.type_id, name)
                        .map_or(0, |value| value.version)
                },
            );
            (*field_id, version, *changed)
        })
        .collect::<Vec<_>>();
    let changed = fixed_changed || dynamic_changes.iter().any(|entry| entry.3);
    let prepared = world
        .resource::<ScriptPacketRevisionStore>()
        .prepare_commit_patch(
            identity,
            Some((fixed.clone(), fixed_changed)),
            &committed_dynamic,
            changed,
        )
        .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    let committed = prepared.result();
    let mut results = Vec::with_capacity(patches.len());
    for patch in patches {
        let assignment = assignment(field_ids, patch.wire.field_id)?;
        let field_revision = match assignment.storage {
            FieldStorage::Fixed => committed.fixed_revision,
            FieldStorage::Dynamic => {
                prepared
                    .field_revision(patch.wire.field_id)
                    .ok_or_else(|| {
                        PacketFailure::new(
                            PacketStatus::Internal,
                            "committed dynamic revision is absent",
                        )
                    })?
            }
        };
        results.push(PatchResult {
            field_id: patch.wire.field_id,
            field_revision,
        });
    }
    let graph_revision = world
        .get_component::<ScriptReferenceTable>(entity)
        .map_or(1, |table| table.graph_revision());
    if fixed_changed
        && world
            .get_resource::<ManagedScriptStore>()
            .is_none_or(|store| store.get(entity, script_type_id).is_none())
    {
        return Err(PacketFailure::new(
            PacketStatus::NotFound,
            "script fixed storage is absent",
        ));
    }
    if staged_dynamic.is_some()
        && world
            .get_resource::<ManagedScriptStore>()
            .is_none_or(|store| store.dynamic_fields(entity).is_none())
    {
        return Err(PacketFailure::new(
            PacketStatus::Internal,
            "dynamic script storage is absent",
        ));
    }
    changed_field_ids.extend(
        dynamic_changes
            .iter()
            .filter(|entry| entry.3)
            .map(|entry| entry.0),
    );
    Ok(StagedScriptPatch {
        type_id: blob.type_id,
        fixed,
        fixed_changed,
        dynamic: staged_dynamic,
        changed,
        prepared,
        changed_field_ids,
        outcome: PatchOutcome {
            owner: request.owner,
            owner_revision: committed.owner_revision,
            fixed_revision: committed.fixed_revision,
            graph_revision,
            results,
        },
    })
}

fn apply_script_patch(
    world: &mut World,
    request: PatchOwnerRecord,
    staged: StagedScriptPatch,
) -> PacketResult<PatchOutcome> {
    let entity = entity_from_bits(request.owner.entity_bits);
    let script_type_id = ScriptTypeId(request.owner.concrete_type_id);
    if staged.changed {
        world
            .resource::<ScriptStorageEpoch>()
            .revision()
            .checked_next()
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
        super::advance_packet_mutation_epoch(world)
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    }
    world
        .resource_mut::<ScriptPacketRevisionStore>()
        .apply_prepared(staged.prepared);
    if staged.fixed_changed {
        world
            .resource_mut::<ManagedScriptStore>()
            .fixed_fields_mut(entity, script_type_id)
            .expect("script storage was prevalidated")
            .copy_from_slice(&staged.fixed);
    }
    if let Some(dynamic) = staged.dynamic {
        world
            .resource_mut::<ManagedScriptStore>()
            .dynamic_fields_mut(entity)
            .expect("dynamic storage was prevalidated")
            .replace_script_from(staged.type_id, dynamic);
    }
    super::publish_field_mutations(world, request.owner, staged.changed_field_ids);
    Ok(staged.outcome)
}

fn script_metadata(
    field_map: &FieldMapResource,
    type_id: u64,
) -> PacketResult<(
    &FieldBlobEntry,
    &acacia_scripting_core::script_packet::DeterministicFieldIds,
)> {
    let blob = field_map
        .get_by_id(type_id)
        .ok_or_else(|| PacketFailure::new(PacketStatus::NotFound, "script type is unknown"))?;
    let field_ids = field_map
        .script_packet_field_ids(type_id)
        .map_err(|error| PacketFailure::new(PacketStatus::Internal, error))?;
    Ok((blob, field_ids))
}

fn assignment(
    field_ids: &acacia_scripting_core::script_packet::DeterministicFieldIds,
    field_id: u32,
) -> PacketResult<&acacia_scripting_core::script_packet::FieldIdAssignment> {
    field_ids
        .assignments()
        .get(field_id.checked_sub(1).unwrap_or(u32::MAX) as usize)
        .filter(|assignment| assignment.id == field_id)
        .ok_or_else(|| PacketFailure::new(PacketStatus::InvalidPacket, "patch field ID is unknown"))
}

fn dynamic_metadata<'a>(
    blob: &'a FieldBlobEntry,
    name: &str,
) -> PacketResult<&'a DynamicFieldEntry> {
    blob.dynamic_fields
        .iter()
        .find(|field| field.name == name)
        .ok_or_else(|| {
            PacketFailure::new(PacketStatus::Internal, "dynamic field metadata is absent")
        })
}

fn validate_dynamic_patch(metadata: &DynamicFieldEntry, bytes: &[u8]) -> PacketResult<()> {
    if metadata.contains_reference_rid() {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "PATCH_NON_REFERENCE cannot write a RID-bearing dynamic field",
        ));
    }
    if !validate_dynamic_field_payload(bytes, metadata) {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            format!("dynamic patch {:?} is not canonical", metadata.name),
        ));
    }
    Ok(())
}

fn encode_response(
    view: &PacketView<'_>,
    outcome: PatchOutcome,
    storage_epoch: u64,
) -> PacketResult<Vec<u8>> {
    let mut response =
        ResponseEncoder::new::<OwnerRevisionRecord>(view.header(), 0, storage_epoch, 1)?;
    let (results_offset, result_count) = response.append_records(&outcome.results)?;
    response.set_top_record(
        0,
        &OwnerRevisionRecord {
            owner: outcome.owner,
            owner_revision: outcome.owner_revision,
            fixed_revision: outcome.fixed_revision,
            graph_revision: outcome.graph_revision,
            patch_results_offset: results_offset,
            patch_result_count: result_count,
        },
    )?;
    response.finish()
}

fn revision_conflict(message: &'static str) -> PacketFailure {
    PacketFailure::new(PacketStatus::RevisionConflict, message)
}

#[cfg(test)]
#[path = "../../../tests/ffi/script/packet/patch/tests.rs"]
mod tests;
