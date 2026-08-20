fn changed_field_ids(
    patches: &[ReferenceMutationPatch],
    field_ids: &acacia_scripting_core::script_packet::DeterministicFieldIds,
) -> PacketResult<Vec<u32>> {
    let mut changed = patches
        .iter()
        .filter(|patch| patch.expected() != patch.replacement())
        .map(|patch| {
            field_ids.id_for_name(patch.field_name()).ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::Internal,
                    "mutation patch has no deterministic field ID",
                )
            })
        })
        .collect::<PacketResult<Vec<_>>>()?;
    changed.sort_unstable();
    changed.dedup();
    Ok(changed)
}

#[allow(clippy::too_many_arguments)]
fn build_mutation_patches(
    world: &World,
    owner_kind: OwnerKind,
    blob: &FieldBlobEntry,
    field_ids: &acacia_scripting_core::script_packet::DeterministicFieldIds,
    payload: &ReferencePayload,
    script_identity: ScriptOwnerIdentity,
    reference_entry: Option<&acacia_scripting_core::ReferenceEntry>,
    fixed_revision: u64,
    decoded: &[DecodedPatch],
) -> PacketResult<Vec<ReferenceMutationPatch>> {
    let mut patches = decoded
        .iter()
        .map(|patch| {
            let assignment = field_ids
                .assignments()
                .get(patch.wire.field_id.saturating_sub(1) as usize)
                .filter(|assignment| assignment.id == patch.wire.field_id)
                .ok_or_else(|| {
                    PacketFailure::new(PacketStatus::InvalidPacket, "PREPARE field ID is unknown")
                })?;
            let (expected, revision) = match assignment.storage {
                FieldStorage::Fixed => {
                    let metadata = blob
                        .fields
                        .iter()
                        .find(|field| field.name == assignment.canonical_name)
                        .ok_or_else(|| {
                            PacketFailure::new(
                                PacketStatus::Internal,
                                "PREPARE fixed field metadata is absent",
                            )
                        })?;
                    let width = element_fixed_size(metadata.type_tag).ok_or_else(|| {
                        PacketFailure::new(
                            PacketStatus::Internal,
                            "PREPARE fixed field has no wire width",
                        )
                    })?;
                    if patch.replacement.len() != width {
                        return Err(PacketFailure::new(
                            PacketStatus::InvalidPacket,
                            "PREPARE fixed patch byte length does not match its field width",
                        ));
                    }
                    let start = usize::from(metadata.ecs_offset);
                    let end = start.checked_add(width).ok_or_else(|| {
                        PacketFailure::new(PacketStatus::Internal, "fixed field range overflow")
                    })?;
                    (
                        payload.fixed().get(start..end).ok_or_else(|| {
                            PacketFailure::new(
                                PacketStatus::Internal,
                                "fixed field lies outside its owner payload",
                            )
                        })?,
                        fixed_revision,
                    )
                }
                FieldStorage::Dynamic => {
                    let metadata = blob
                        .dynamic_fields
                        .iter()
                        .find(|field| field.name == assignment.canonical_name)
                        .ok_or_else(|| {
                            PacketFailure::new(
                                PacketStatus::Internal,
                                "PREPARE dynamic field metadata is absent",
                            )
                        })?;
                    if !metadata.contains_reference_rid()
                        && !validate_dynamic_field_payload(&patch.replacement, metadata)
                    {
                        return Err(PacketFailure::new(
                            PacketStatus::InvalidPacket,
                            format!("PREPARE dynamic patch {:?} is not canonical", metadata.name),
                        ));
                    }
                    let revision = match owner_kind {
                        OwnerKind::Script => world
                            .resource::<ScriptPacketRevisionStore>()
                            .field_revision(script_identity, patch.wire.field_id),
                        OwnerKind::Reference => reference_entry
                            .and_then(|entry| entry.dynamic_revision(&assignment.canonical_name)),
                    }
                    .ok_or_else(|| {
                        PacketFailure::new(
                            PacketStatus::Internal,
                            "PREPARE dynamic field revision is absent",
                        )
                    })?;
                    (
                        payload
                            .dynamic()
                            .get(&assignment.canonical_name)
                            .map(Vec::as_slice)
                            .ok_or_else(|| {
                                PacketFailure::new(
                                    PacketStatus::Internal,
                                    "PREPARE dynamic field payload is absent",
                                )
                            })?,
                        revision,
                    )
                }
            };
            if patch.wire.expected_field_revision != revision {
                return Err(revision_conflict("mutation field changed before PREPARE"));
            }
            Ok(ReferenceMutationPatch::new(
                assignment.canonical_name.clone(),
                expected.to_vec(),
                patch.replacement.clone(),
            ))
        })
        .collect::<PacketResult<Vec<_>>>()?;
    patches.sort_by(|left, right| {
        left.field_name()
            .encode_utf16()
            .cmp(right.field_name().encode_utf16())
    });
    Ok(patches)
}

fn build_nodes(world: &World, decoded: &[DecodedNode]) -> PacketResult<Vec<DetachedReferenceNode>> {
    let fields = world.resource::<FieldMapResource>();
    let schema = fields.reference_schema();
    decoded
        .iter()
        .map(|node| {
            let layout_id = schema
                .reference_layout_id(node.wire.concrete_type_id)
                .ok_or_else(|| {
                    PacketFailure::new(
                        PacketStatus::NotFound,
                        "PREPARE adoption reference type is unknown",
                    )
                })?
                .get();
            if layout_id != node.wire.expected_layout_id {
                return Err(PacketFailure::new(
                    PacketStatus::IdentityMismatch,
                    "PREPARE adoption reference layout changed",
                ));
            }
            let field_ids = fields
                .reference_packet_field_ids(node.wire.concrete_type_id)
                .map_err(|error| PacketFailure::new(PacketStatus::Internal, error))?;
            let mut dynamic = BTreeMap::new();
            for field in &node.fields {
                let assignment = field_ids
                    .assignments()
                    .get(field.wire.field_id.saturating_sub(1) as usize)
                    .filter(|assignment| assignment.id == field.wire.field_id)
                    .ok_or_else(|| {
                        PacketFailure::new(
                            PacketStatus::InvalidPacket,
                            "PREPARE adoption field ID is unknown",
                        )
                    })?;
                if assignment.storage != FieldStorage::Dynamic
                    || dynamic
                        .insert(assignment.canonical_name.clone(), field.data.clone())
                        .is_some()
                {
                    return Err(PacketFailure::new(
                        PacketStatus::InvalidPacket,
                        "PREPARE adoption fields must be unique dynamic fields",
                    ));
                }
            }
            let payload = ReferencePayload::new(node.fixed.clone(), dynamic);
            schema
                .canonicalize_reference_payload(node.wire.concrete_type_id, &payload)
                .map_err(|error| {
                    PacketFailure::new(PacketStatus::InvalidPacket, error.to_string())
                })?;
            Ok(DetachedReferenceNode::new(
                node.wire.concrete_type_id,
                payload,
            ))
        })
        .collect()
}

fn collect_script_roots(
    world: &mut World,
    entity: acacia_core::Entity,
    table: &ScriptReferenceTable,
    replacement: Option<(ScriptOwnerIdentity, &ReferencePayload)>,
) -> PacketResult<Vec<ReferenceRoot>> {
    if world
        .get_component::<PendingScriptFields>(entity)
        .is_some_and(|pending| !pending.is_empty())
    {
        return table
            .iter()
            .map(|(id, _)| {
                table.root(id).map_err(|error| {
                    PacketFailure::new(PacketStatus::InvalidPacket, error.to_string())
                })
            })
            .collect();
    }

    let stored = world
        .get_resource::<ManagedScriptStore>()
        .map(|store| {
            store
                .scripts_for_entity(entity)
                .map(|(type_id, _)| type_id)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let mut roots = BTreeSet::new();
    for type_id in stored {
        let blob = world
            .resource::<FieldMapResource>()
            .get_by_id(type_id.0)
            .cloned()
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::Internal, "attached script metadata is absent")
            })?;
        let payload = if replacement
            .as_ref()
            .is_some_and(|(identity, _)| identity.type_id == blob.type_id)
        {
            replacement
                .as_ref()
                .map(|(_, payload)| (*payload).clone())
                .expect("replacement presence was checked")
        } else {
            let fixed = copy_fixed(world, entity, type_id, blob.blob_size as usize)?;
            script_payload(world, entity, &blob, fixed)?
        };
        for root in table
            .roots_from_script_payload(blob.type_id, &payload)
            .map_err(|error| PacketFailure::new(PacketStatus::InvalidPacket, error.to_string()))?
        {
            roots.insert(root.id());
        }
    }
    roots
        .into_iter()
        .map(|id| {
            table
                .root(id)
                .map_err(|error| PacketFailure::new(PacketStatus::InvalidPacket, error.to_string()))
        })
        .collect()
}

fn script_dynamic_versions(
    world: &World,
    entity: acacia_core::Entity,
    blob: &FieldBlobEntry,
    field_ids: &acacia_scripting_core::script_packet::DeterministicFieldIds,
) -> PacketResult<Vec<(u32, u64)>> {
    let dynamic = world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| {
            store
                .dynamic_fields(entity)
                .map(|fields| fields.clone_script(blob.type_id))
        });
    blob.dynamic_fields
        .iter()
        .map(|metadata| {
            let field_id = field_ids.id_for_name(&metadata.name).ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::Internal,
                    "script dynamic field has no deterministic ID",
                )
            })?;
            Ok((
                field_id,
                dynamic
                    .as_ref()
                    .and_then(|fields| fields.get(blob.type_id, &metadata.name))
                    .map_or(0, |value| value.version),
            ))
        })
        .collect()
}

type DynamicFieldCommit = (u32, u64, bool);
type StagedScriptDynamic = (Option<DynamicScriptFields>, Vec<DynamicFieldCommit>);

fn stage_script_dynamic(
    world: &World,
    entity: acacia_core::Entity,
    blob: &FieldBlobEntry,
    field_ids: &acacia_scripting_core::script_packet::DeterministicFieldIds,
    previous: &ReferencePayload,
    next: &ReferencePayload,
) -> PacketResult<StagedScriptDynamic> {
    let writes = blob
        .dynamic_fields
        .iter()
        .filter_map(|field| {
            let previous = previous.dynamic().get(&field.name)?;
            let next = next.dynamic().get(&field.name)?;
            (previous != next)
                .then_some((field.name.clone(), DynamicFieldValue::binary(next.clone())))
        })
        .collect::<Vec<_>>();
    let staged = if writes.is_empty() {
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
                PacketFailure::new(
                    PacketStatus::Internal,
                    "script dynamic storage is absent before PREPARE",
                )
            })?;
        fields.set_batch(blob.type_id, writes);
        Some(fields)
    };
    let committed = blob
        .dynamic_fields
        .iter()
        .map(|metadata| {
            let field_id = field_ids.id_for_name(&metadata.name).ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::Internal,
                    "script dynamic field has no deterministic ID",
                )
            })?;
            let changed =
                previous.dynamic().get(&metadata.name) != next.dynamic().get(&metadata.name);
            let version = staged.as_ref().map_or_else(
                || {
                    world
                        .get_resource::<ManagedScriptStore>()
                        .map_or(0, |store| {
                            store
                                .dynamic_fields(entity)
                                .and_then(|fields| fields.get(blob.type_id, &metadata.name))
                                .map_or(0, |value| value.version)
                        })
                },
                |fields| {
                    fields
                        .get(blob.type_id, &metadata.name)
                        .map_or(0, |value| value.version)
                },
            );
            Ok((field_id, version, changed))
        })
        .collect::<PacketResult<Vec<_>>>()?;
    Ok((staged, committed))
}

fn external_owner(raw: u64) -> PacketResult<Option<ReferenceOwnerId>> {
    if raw == 0 {
        Ok(None)
    } else {
        ReferenceOwnerId::new(raw)
            .map(Some)
            .map_err(|error| PacketFailure::new(PacketStatus::IdentityMismatch, error.to_string()))
    }
}

fn revision_conflict(message: &'static str) -> PacketFailure {
    PacketFailure::new(PacketStatus::RevisionConflict, message)
}
