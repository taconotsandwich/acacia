use acacia_ecs::World;
use acacia_scripting_core::script_packet::revision::ScriptStorageEpoch;
use acacia_scripting_core::script_packet::wire::{PacketView, PrepareReceipt};

use super::decode::{PacketResult, ResponseEncoder};
use super::transaction::{
    PreparedTransactionRegistry, require_active_serial, require_entry_serial,
};

pub(super) fn handle(view: &PacketView<'_>, world: &mut World) -> PacketResult<Vec<u8>> {
    view.validate_empty_body()?;
    let active_serial = require_active_serial(world)?;
    let transaction_id = view.header().transaction_id;
    {
        let registry = world.resource::<PreparedTransactionRegistry>();
        let entry = registry.get(transaction_id)?;
        require_entry_serial(entry, active_serial)?;
    }
    world
        .resource_mut::<PreparedTransactionRegistry>()
        .remove(transaction_id)?;
    ResponseEncoder::new::<PrepareReceipt>(
        view.header(),
        transaction_id,
        world.resource::<ScriptStorageEpoch>().get(),
        0,
    )?
    .finish()
}
