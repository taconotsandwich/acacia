use acacia_ecs::World;
use acacia_scripting_core::field_map::{
    element_fixed_size, validate_dynamic_field_payload, DynamicFieldEntry, FieldBlobEntry,
    FieldMapResource, FIELD_TAG_REFERENCE_RID,
};
use acacia_scripting_core::reference_table::{ReferenceId, ReferencePayload};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::revision::{FieldStorage, ScriptStorageEpoch};
use acacia_scripting_core::script_packet::wire::{
    NonReferencePatch, OwnerKey, OwnerKind, OwnerRevisionRecord, PacketStatus, PacketView,
    PatchOwnerRecord, PatchResult, WireRange,
};
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{DynamicFieldValue, ManagedScriptStore, ScriptReferenceTable};

use super::decode::{validate_top_level, PacketFailure, PacketResult, ResponseEncoder};
use super::fetch::copy_fixed;
use super::owner::{
    entity_from_bits, validate_script_attachment, ScriptOwnerIdentity, ScriptPacketRevisionStore,
};
use super::transaction::PreparedTransactionRegistry;

mod entry;

pub(super) use entry::handle;
use entry::{DecodedPatch, PatchOutcome};

fn patch_script(
    world: &mut World,
    request: PatchOwnerRecord,
    patches: &[DecodedPatch],
) -> PacketResult<PatchOutcome> {
    let entity = entity_from_bits(request.owner.entity_bits);
    if !world.is_alive(entity) {
        return Err(PacketFailure::new(
            PacketStatus::NotFound,
            "script owner entity is dead",
        ));
    }
    let (blob, field_ids, layout_id) = {
        let fields = world.resource::<FieldMapResource>();
        (
            fields
                .get_by_id(request.owner.concrete_type_id)
                .cloned()
                .ok_or_else(|| {
                    PacketFailure::new(PacketStatus::NotFound, "script type is unknown")
                })?,
            fields
                .script_packet_field_ids(request.owner.concrete_type_id)
                .map_err(|error| PacketFailure::new(PacketStatus::Internal, error))?
                .clone(),
            fields
                .script_packet_layout_id(request.owner.concrete_type_id)
                .map_err(|error| PacketFailure::new(PacketStatus::Internal, error))?,
        )
    };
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

    let mut fixed = copy_fixed(world, entity, script_type_id, fixed_length)?;

    let identity = ScriptOwnerIdentity::from(request.owner);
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
    let observed = world
        .resource_mut::<ScriptPacketRevisionStore>()
        .observe(identity, Some(fixed.as_slice()), &dynamic_versions)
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

    let mut fixed_changed = false;
    let mut changed_field_ids = Vec::new();
    let mut dynamic_changes = Vec::<(u32, String, Vec<u8>, bool)>::new();
    for patch in patches {
        let assignment = assignment(&field_ids, patch.wire.field_id)?;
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
                let metadata = dynamic_metadata(&blob, &assignment.canonical_name)?;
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
        let assignment = assignment(&field_ids, patch.wire.field_id)?;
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
    if changed {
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
        .apply_prepared(prepared);
    if fixed_changed {
        world
            .resource_mut::<ManagedScriptStore>()
            .fixed_fields_mut(entity, script_type_id)
            .expect("script storage was prevalidated")
            .copy_from_slice(&fixed);
    }
    if let Some(staged) = staged_dynamic {
        world
            .resource_mut::<ManagedScriptStore>()
            .dynamic_fields_mut(entity)
            .expect("dynamic storage was prevalidated")
            .replace_script_from(blob.type_id, staged);
    }
    changed_field_ids.extend(
        dynamic_changes
            .iter()
            .filter(|entry| entry.3)
            .map(|entry| entry.0),
    );
    super::publish_field_mutations(world, request.owner, changed_field_ids);
    Ok(PatchOutcome {
        owner: request.owner,
        owner_revision: committed.owner_revision,
        fixed_revision: committed.fixed_revision,
        graph_revision,
        results,
    })
}

fn patch_reference(
    world: &mut World,
    request: PatchOwnerRecord,
    patches: &[DecodedPatch],
) -> PacketResult<PatchOutcome> {
    let entity = entity_from_bits(request.owner.entity_bits);
    let reference_id = ReferenceId::new(request.owner.reference_id)
        .map_err(|error| PacketFailure::new(PacketStatus::IdentityMismatch, error.to_string()))?;
    let (entry, blob, field_ids, graph_revision) = {
        let table = world
            .get_component::<ScriptReferenceTable>(entity)
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::NotFound, "reference table is absent")
            })?;
        if table.owner().get() != request.owner.table_owner_id {
            return Err(PacketFailure::new(
                PacketStatus::IdentityMismatch,
                "reference table owner identity changed",
            ));
        }
        let entry = table.get(reference_id).cloned().ok_or_else(|| {
            PacketFailure::new(PacketStatus::NotFound, "reference owner is absent")
        })?;
        if entry.concrete_type_id() != request.owner.concrete_type_id
            || entry.layout_id().get() != request.owner.layout_id
        {
            return Err(PacketFailure::new(
                PacketStatus::IdentityMismatch,
                "reference owner type or layout identity changed",
            ));
        }
        let fields = world.resource::<FieldMapResource>();
        let blob = fields
            .reference_type_by_id(entry.concrete_type_id())
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::Internal, "reference metadata is absent")
            })?
            .field_blob
            .clone();
        let ids = fields
            .reference_packet_field_ids(entry.concrete_type_id())
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error))?
            .clone();
        (entry, blob, ids, table.graph_revision())
    };
    if entry.owner_revision() != request.expected_owner_revision {
        return Err(revision_conflict(
            "reference owner revision changed before PATCH_NON_REFERENCE",
        ));
    }

    let mut fixed = entry.fixed().to_vec();
    let mut dynamic = entry.dynamic().clone();
    let mut fixed_changed = false;
    let mut dynamic_changed = false;
    let mut changed_field_ids = Vec::new();
    for patch in patches {
        let assignment = assignment(&field_ids, patch.wire.field_id)?;
        match assignment.storage {
            FieldStorage::Fixed => {
                if patch.wire.expected_field_revision != entry.fixed_revision() {
                    return Err(revision_conflict(
                        "reference fixed revision changed before patch",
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
                let revision = entry
                    .dynamic_revision(&assignment.canonical_name)
                    .ok_or_else(|| {
                        PacketFailure::new(PacketStatus::Internal, "dynamic revision is absent")
                    })?;
                if patch.wire.expected_field_revision != revision {
                    return Err(revision_conflict(
                        "reference dynamic revision changed before patch",
                    ));
                }
                let metadata = dynamic_metadata(&blob, &assignment.canonical_name)?;
                validate_dynamic_patch(metadata, &patch.value)?;
                let current = dynamic.get(&metadata.name).ok_or_else(|| {
                    PacketFailure::new(PacketStatus::Internal, "reference dynamic field is absent")
                })?;
                if current != &patch.value {
                    dynamic.insert(metadata.name.clone(), patch.value.clone());
                    dynamic_changed = true;
                    changed_field_ids.push(patch.wire.field_id);
                }
            }
        }
    }
    let changed = fixed_changed || dynamic_changed;
    if changed {
        let payload = ReferencePayload::new(fixed, dynamic);
        let (expected_owner, expected_revision, mut staged) = {
            let table = world
                .get_component::<ScriptReferenceTable>(entity)
                .ok_or_else(|| {
                    PacketFailure::new(PacketStatus::NotFound, "reference table is absent")
                })?;
            (table.owner(), table.revision(), table.staged_snapshot())
        };
        staged
            .replace_payload(reference_id, payload)
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
        super::advance_packet_mutation_epoch(world)
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
        world
            .get_component_mut::<ScriptReferenceTable>(entity)
            .ok_or_else(|| PacketFailure::new(PacketStatus::NotFound, "reference table is absent"))?
            .commit_staged(expected_owner, expected_revision, staged)
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    }
    let table = world
        .get_component::<ScriptReferenceTable>(entity)
        .ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::NotFound,
                "reference table is absent after patch",
            )
        })?;
    let entry = table.get(reference_id).ok_or_else(|| {
        PacketFailure::new(
            PacketStatus::NotFound,
            "reference owner is absent after patch",
        )
    })?;
    let mut results = Vec::with_capacity(patches.len());
    for patch in patches {
        let assignment = assignment(&field_ids, patch.wire.field_id)?;
        results.push(PatchResult {
            field_id: patch.wire.field_id,
            field_revision: match assignment.storage {
                FieldStorage::Fixed => entry.fixed_revision(),
                FieldStorage::Dynamic => entry
                    .dynamic_revision(&assignment.canonical_name)
                    .ok_or_else(|| {
                        PacketFailure::new(PacketStatus::Internal, "dynamic revision is absent")
                    })?,
            },
        });
    }
    let outcome = PatchOutcome {
        owner: request.owner,
        owner_revision: entry.owner_revision(),
        fixed_revision: entry.fixed_revision(),
        graph_revision: if changed {
            table.graph_revision()
        } else {
            graph_revision
        },
        results,
    };
    drop(table);
    super::publish_field_mutations(world, request.owner, changed_field_ids);
    Ok(outcome)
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
