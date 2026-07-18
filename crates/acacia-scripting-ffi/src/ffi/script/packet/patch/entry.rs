use super::*;

pub(super) struct DecodedPatch {
    pub(super) wire: NonReferencePatch,
    pub(super) value: Vec<u8>,
}

pub(super) struct PatchOutcome {
    pub(super) owner: OwnerKey,
    pub(super) owner_revision: u64,
    pub(super) fixed_revision: u64,
    pub(super) graph_revision: u64,
    pub(super) results: Vec<PatchResult>,
}

pub(crate) fn handle(view: &PacketView<'_>, world: &mut World) -> PacketResult<Vec<u8>> {
    let owners = validate_top_level::<PatchOwnerRecord>(view)?;
    if owners.len() != 1 {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "PATCH_NON_REFERENCE requires exactly one owner record",
        ));
    }
    let owner = owners[0];
    let patches = decode_patches(view, owner)?;
    if patches.is_empty() {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "PATCH_NON_REFERENCE requires at least one patch",
        ));
    }
    validate_script_attachment(world, owner.owner)?;
    if world
        .get_resource::<PreparedTransactionRegistry>()
        .is_some_and(|registry| registry.has_entity_lock(owner.owner.entity_bits))
    {
        return Err(PacketFailure::new(
            PacketStatus::TransactionState,
            "PATCH_NON_REFERENCE cannot mutate an entity with an active reference transaction",
        ));
    }
    let outcome = match owner.owner.owner_kind {
        OwnerKind::Script => patch_script(world, owner, &patches)?,
        OwnerKind::Reference => patch_reference(world, owner, &patches)?,
    };
    let storage_epoch = world.resource::<ScriptStorageEpoch>().get();
    encode_response(view, outcome, storage_epoch)
}

fn decode_patches(
    view: &PacketView<'_>,
    owner: PatchOwnerRecord,
) -> PacketResult<Vec<DecodedPatch>> {
    let patches = view.records::<NonReferencePatch>(
        owner.patches_offset,
        owner.patch_count,
        "PATCH_NON_REFERENCE patches",
    )?;
    let patch_range = WireRange::records::<NonReferencePatch>(
        owner.patches_offset,
        owner.patch_count,
        "PATCH_NON_REFERENCE patches",
    )?;
    let mut ranges = Vec::with_capacity(patches.len() + 1);
    ranges.push(patch_range);
    for patch in &patches {
        ranges.push(WireRange::bytes(
            patch.value_offset,
            patch.value_length,
            "PATCH_NON_REFERENCE value",
        )?);
    }
    view.validate_canonical_subranges(
        WireRange::bytes(
            view.header().payload_offset,
            view.header().payload_length,
            "PATCH_NON_REFERENCE payload",
        )?,
        &ranges,
    )?;
    if patches
        .windows(2)
        .any(|pair| pair[0].field_id >= pair[1].field_id)
    {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "PATCH_NON_REFERENCE fields must be unique and ascending",
        ));
    }
    patches
        .into_iter()
        .map(|wire| {
            Ok(DecodedPatch {
                value: view
                    .byte_range(
                        wire.value_offset,
                        wire.value_length,
                        "PATCH_NON_REFERENCE value",
                    )?
                    .to_vec(),
                wire,
            })
        })
        .collect()
}
