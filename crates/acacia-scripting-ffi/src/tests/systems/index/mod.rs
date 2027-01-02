use acacia_core::engine::EntityBits;
use acacia_ecs::{Children, Disabled, Parent};
use acacia_script_fields::reference_table::GCHandle;
use acacia_scripting_core::ManagedScriptEntry;

use super::*;

const LAYOUT_FINGERPRINT: u64 = 0x2c9e_4971_a62f_8d10;

fn register(map: &mut ScriptTypeMap, script_type_id: ScriptTypeId, mask: CallbackMask) {
    map.register(
        script_type_id,
        format!("Script{}", script_type_id.value()),
        LAYOUT_FINGERPRINT,
        mask,
    );
}

fn slot(entity: Entity, gc_handle: u64, mask: CallbackMask) -> ScriptSlot {
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let mut slot = ScriptSlot::new(GCHandle(gc_handle), entity_bits, mask);
    slot.started = 1;
    slot
}

mod activity_changes;
mod metadata;
mod mutation;
mod stress;
