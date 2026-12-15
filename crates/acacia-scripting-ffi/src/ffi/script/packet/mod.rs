mod abort;
mod commit;
mod decode;
mod fetch;
mod fetch_prepared;
mod install;
mod owner;
mod patch;
mod prepare;
mod transaction;

#[cfg(test)]
#[path = "../../../tests/ffi/script/packet/mod.rs"]
mod tests;

use acacia_scripting_core::abi::guard_or;
use acacia_scripting_core::ffi::access::write_world;
use acacia_scripting_core::script_fatal::{self, EngineAccessFatal, EngineAccessViolation};
use acacia_scripting_core::script_packet::ScriptStorageEpoch;
use acacia_scripting_core::script_packet::limits::MAX_PACKET_BYTES;
use acacia_scripting_core::script_packet::wire::{
    Opcode, OwnerKind, PACKET_HEADER_BYTES, PacketHeader, PacketStatus, PacketView, read_u16, read_u64,
};
use acacia_scripting_core::script_packet::{Revision, RevisionExhausted};
use acacia_scripting_core::{
    ScriptMutationJournal, ScriptStorageMutation, ScriptStorageMutationObserver,
    advance_or_join_script_storage_mutation_publication, advance_script_storage_mutation_publication,
};

use self::decode::{PacketFailure, PacketResult, decode_request, error_response};
use self::owner::ScriptPacketRevisionStore;
use self::transaction::PreparedTransactionRegistry;

/// # Safety
///
/// When non-null, `packet_ptr` must point to `packet_len` readable and writable
/// bytes; the buffer is overwritten in place with the response.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_exchange(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    guard_or(
        || PacketStatus::Internal.into(),
        || {
            let capacity = packet_len as usize;
            if packet_ptr.is_null() || !(PACKET_HEADER_BYTES..=MAX_PACKET_BYTES).contains(&capacity) {
                return PacketStatus::InvalidPacket.into();
            }
            // SAFETY: `packet_ptr` was checked non-null and `capacity` (`packet_len`) bounded to
            // `PACKET_HEADER_BYTES..=MAX_PACKET_BYTES` above, so the length is far below isize::MAX. The
            // `# Safety` contract gives `packet_len` readable and writable bytes; the managed
            // `NativeScriptPacketExchange` pins that span with `fixed` and does not touch it until this
            // synchronous call returns, so the mutable slice is exclusive for its whole lifetime. u8 needs
            // no alignment.
            let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, capacity) };
            let fallback = fallback_request(packet);
            let result = guard_or(|| None, || Some(exchange(packet)));
            let (request, response) = match result {
                Some(Ok(result)) => result,
                Some(Err((request, failure))) => {
                    if is_fatal_status(failure.status) {
                        report_packet_fatal(&failure.message);
                    }
                    let response = error_response(request, failure.status, None, &failure.message);
                    (request, response)
                }
                None => {
                    report_packet_fatal("native script packet exchange panicked");
                    let response = error_response(
                        fallback,
                        PacketStatus::Internal,
                        None,
                        "native script packet exchange panicked",
                    );
                    (fallback, response)
                }
            };

            let response = if response.len() > capacity {
                error_response(request, PacketStatus::BufferTooSmall, Some(response.len()), "")
            } else {
                response
            };
            packet.fill(0);
            packet[..response.len()].copy_from_slice(&response);
            PacketHeader::decode(packet)
                .map(|header| header.status.into())
                .unwrap_or_else(|_| u32::from(PacketStatus::Internal))
        },
    )
}

fn exchange(packet: &[u8]) -> Result<(PacketHeader, Vec<u8>), (PacketHeader, PacketFailure)> {
    let request = match PacketHeader::decode(packet) {
        Ok(header) => header,
        Err(error) => {
            let fallback = fallback_request(packet);
            return Err((fallback, error.into()));
        }
    };
    let view = decode_request(packet).map_err(|failure| (request, failure))?;
    let response = write_world(|world| {
        if world.get_resource::<ScriptStorageEpoch>().is_none() {
            world.insert_resource(ScriptStorageEpoch::default());
        }
        if world.get_resource::<ScriptMutationJournal>().is_none() {
            world.insert_resource(ScriptMutationJournal::default());
        }
        if world.get_resource::<ScriptPacketRevisionStore>().is_none() {
            world.insert_resource(ScriptPacketRevisionStore::default());
        }
        if world.get_resource::<ScriptStorageMutationObserver>().is_none() {
            install_script_storage_mutation_observer(world);
        }
        if world.get_resource::<PreparedTransactionRegistry>().is_none() {
            world.insert_resource(PreparedTransactionRegistry::default());
        }
        dispatch(&view, world, packet.len())
    })
    .ok_or_else(|| {
        (
            request,
            PacketFailure::new(PacketStatus::AccessViolation, "no active scripting world"),
        )
    })?
    .map_err(|failure| (request, failure))?;
    Ok((request, response))
}

fn dispatch(view: &PacketView<'_>, world: &mut acacia_ecs::World, capacity: usize) -> PacketResult<Vec<u8>> {
    match view.header().opcode {
        Opcode::Fetch => fetch::handle(view, world),
        Opcode::PatchNonReference => patch::handle(view, world),
        Opcode::InstallHandles => install::handle(view, world),
        Opcode::Prepare => prepare::handle(view, world),
        Opcode::FetchPrepared => fetch_prepared::handle(view, world, capacity),
        Opcode::Commit => commit::handle(view, world),
        Opcode::Abort => abort::handle(view, world),
        opcode => Err(PacketFailure::new(
            PacketStatus::TransactionState,
            format!(
                "{} is not implemented by this packet exchange",
                decode::opcode_name(opcode)
            ),
        )),
    }
}

pub(crate) fn abort_expired_transactions(world: &mut acacia_ecs::World, serial: u64) {
    if let Some(registry) = world.get_resource_mut::<PreparedTransactionRegistry>() {
        registry.abort_serial(serial);
    }
}

pub(super) fn install_script_storage_mutation_observer(world: &mut acacia_ecs::World) {
    world.insert_resource(ScriptStorageMutationObserver::new(
        evict_removed_script_storage_mutations,
    ));
}

fn evict_removed_script_storage_mutations(world: &mut acacia_ecs::World, mutations: &[ScriptStorageMutation]) {
    let Some(revisions) = world.get_resource_mut::<ScriptPacketRevisionStore>() else {
        return;
    };
    for mutation in mutations {
        let owner = mutation.owner();
        if mutation.is_removed() && owner.owner_kind == OwnerKind::Script {
            revisions.evict_owner(owner::ScriptOwnerIdentity::from(owner));
        }
    }
}

fn fallback_request(packet: &[u8]) -> PacketHeader {
    let opcode = read_u16(packet, 8)
        .ok()
        .and_then(|raw| Opcode::try_from(raw).ok())
        .unwrap_or(Opcode::Fetch);
    let request_id = read_u64(packet, 40).ok().filter(|value| *value != 0).unwrap_or(1);
    let mut request = PacketHeader::request(opcode, request_id);
    request.transaction_id = read_u64(packet, 48).unwrap_or(0);
    request
}

fn is_fatal_status(status: PacketStatus) -> bool {
    matches!(
        status,
        PacketStatus::RevisionConflict
            | PacketStatus::AccessViolation
            | PacketStatus::Internal
            | PacketStatus::FatalManaged
    )
}

fn report_packet_fatal(message: &str) {
    script_fatal::report(EngineAccessFatal {
        violation: EngineAccessViolation::Unknown,
        entity_bits: 0,
        script_type_id: 0,
        message: message.to_owned(),
    });
}

pub(super) fn script_owner_removed(
    world: &mut acacia_ecs::World,
    entity_bits: u64,
    type_id: u64,
    attachment_identity: u64,
) -> Result<Revision, RevisionExhausted> {
    let layout_id = world
        .get_resource::<acacia_script_fields::field_map::FieldMapResource>()
        .and_then(|fields| fields.script_packet_layout_id(type_id).ok());
    if let Some(revisions) = world.get_resource_mut::<ScriptPacketRevisionStore>() {
        if let Some(layout_id) = layout_id {
            revisions.evict_owner(owner::ScriptOwnerIdentity {
                entity_bits,
                type_id,
                layout_id,
                attachment_identity,
            });
        } else {
            revisions.evict_script_type(entity_bits, type_id);
        }
    }
    let revision = advance_storage_epoch(world)?;
    let owner = layout_id.and_then(|layout_id| {
        acacia_scripting_core::script_packet::wire::OwnerKey::script(
            entity_bits,
            type_id,
            layout_id,
            attachment_identity,
        )
        .ok()
    });
    let journal = mutation_journal(world);
    if let Some(owner) = owner {
        journal.record_owner_resync(owner);
    } else {
        journal.force_full_resync();
    }
    Ok(revision)
}

#[cfg(test)]
pub(crate) fn seed_script_owner_revision_for_test(world: &mut acacia_ecs::World, entity_bits: u64, type_id: u64) {
    if world.get_resource::<ScriptPacketRevisionStore>().is_none() {
        world.insert_resource(ScriptPacketRevisionStore::default());
    }
    world
        .resource_mut::<ScriptPacketRevisionStore>()
        .observe(
            owner::ScriptOwnerIdentity {
                entity_bits,
                type_id,
                layout_id: 0,
                attachment_identity: 0,
            },
            &[(71, 1)],
        )
        .expect("seed script packet owner revision");
}

#[cfg(test)]
pub(crate) fn script_owner_revision_exists_for_test(world: &acacia_ecs::World, entity_bits: u64, type_id: u64) -> bool {
    world
        .get_resource::<ScriptPacketRevisionStore>()
        .is_some_and(|revisions| revisions.contains_script_type(entity_bits, type_id))
}

pub(super) fn script_entity_removed(
    world: &mut acacia_ecs::World,
    entity_bits: u64,
) -> Result<Revision, RevisionExhausted> {
    if let Some(revisions) = world.get_resource_mut::<ScriptPacketRevisionStore>() {
        revisions.evict_entity(entity_bits);
    }
    let revision = advance_storage_epoch(world)?;
    mutation_journal(world).force_full_resync();
    Ok(revision)
}

pub(super) fn script_storage_reset(world: &mut acacia_ecs::World) -> Result<Revision, RevisionExhausted> {
    if let Some(revisions) = world.get_resource_mut::<ScriptPacketRevisionStore>() {
        revisions.clear();
    }
    let revision = advance_storage_epoch(world)?;
    mutation_journal(world).force_full_resync();
    Ok(revision)
}

pub(super) fn publish_field_mutations(
    world: &mut acacia_ecs::World,
    owner: acacia_scripting_core::script_packet::wire::OwnerKey,
    field_ids: impl IntoIterator<Item = u32>,
) {
    let journal = mutation_journal(world);
    for field_id in field_ids {
        journal.record_field(owner, field_id);
    }
}

pub(super) fn publish_owner_resync(
    world: &mut acacia_ecs::World,
    owner: acacia_scripting_core::script_packet::wire::OwnerKey,
) {
    mutation_journal(world).record_owner_resync(owner);
}

fn mutation_journal(world: &mut acacia_ecs::World) -> &mut ScriptMutationJournal {
    if world.get_resource::<ScriptMutationJournal>().is_none() {
        world.insert_resource(ScriptMutationJournal::default());
    }
    world.resource_mut::<ScriptMutationJournal>()
}

fn advance_storage_epoch(world: &mut acacia_ecs::World) -> Result<Revision, RevisionExhausted> {
    advance_or_join_script_storage_mutation_publication(world)
}

fn advance_packet_mutation_epoch(world: &mut acacia_ecs::World) -> Result<Revision, RevisionExhausted> {
    advance_script_storage_mutation_publication(world)
}
