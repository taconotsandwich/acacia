use acacia_scripting_core::reference_table::{ReferenceId, ReferencePayload};

use super::*;

pub(super) fn patch_reference(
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
        super::super::advance_packet_mutation_epoch(world)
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
    super::super::publish_field_mutations(world, request.owner, changed_field_ids);
    Ok(outcome)
}
