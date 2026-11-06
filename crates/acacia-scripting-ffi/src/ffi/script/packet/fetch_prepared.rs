use acacia_ecs::World;
use acacia_scripting_core::script_packet::revision::ScriptStorageEpoch;
use acacia_scripting_core::script_packet::wire::{
    AdoptionIdentity, PacketView, PreparedPlanHeader, RetirementIdentity,
};

use super::decode::{PacketResult, ResponseEncoder};
use super::transaction::{
    PreparedTransactionRegistry, digest_to_wire, map_transaction_error, require_active_serial,
    require_entry_serial,
};

pub(super) fn handle(
    view: &PacketView<'_>,
    world: &mut World,
    capacity: usize,
) -> PacketResult<Vec<u8>> {
    view.validate_empty_body()?;
    let active_serial = require_active_serial(world)?;
    let transaction_id = view.header().transaction_id;
    let storage_epoch = world.resource::<ScriptStorageEpoch>().get();
    let response = {
        let registry = world.resource::<PreparedTransactionRegistry>();
        let entry = registry.get(transaction_id)?;
        require_entry_serial(entry, active_serial)?;
        let adoptions = entry
            .transaction
            .adoptions()
            .iter()
            .map(|adoption| AdoptionIdentity {
                local_reference_id: adoption.local_id(),
                table_owner_id: adoption.table_owner_id(),
                final_reference_id: adoption.reference_id(),
                concrete_type_id: adoption.concrete_type_id(),
                layout_id: adoption.layout_id(),
            })
            .collect::<Vec<_>>();
        let retirements = entry
            .transaction
            .retirements()
            .iter()
            .map(|retirement| RetirementIdentity {
                table_owner_id: retirement.table_owner_id(),
                reference_id: retirement.reference_id(),
                concrete_type_id: retirement.concrete_type_id(),
                layout_id: retirement.layout_id(),
                gc_handle: retirement.gc_handle(),
                reason: retirement.reason() as u32,
            })
            .collect::<Vec<_>>();
        let mut response = ResponseEncoder::new::<PreparedPlanHeader>(
            view.header(),
            transaction_id,
            storage_epoch,
            1,
        )?;
        let (adoptions_offset, adoption_count) = response.append_records(&adoptions)?;
        let (retirements_offset, retirement_count) = response.append_records(&retirements)?;
        response.set_top_record(
            0,
            &PreparedPlanHeader {
                plan_digest: digest_to_wire(entry.transaction.digest()),
                adoptions_offset,
                adoption_count,
                retirements_offset,
                retirement_count,
            },
        )?;
        response.finish()?
    };
    if response.len() > capacity {
        return Ok(response);
    }
    let entry = world
        .resource_mut::<PreparedTransactionRegistry>()
        .get_mut(transaction_id)?;
    require_entry_serial(entry, active_serial)?;
    entry
        .transaction
        .mark_fetched()
        .map_err(map_transaction_error)?;
    Ok(response)
}
