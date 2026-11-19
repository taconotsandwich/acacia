use acacia_core::Entity;

use crate::BehaviorVm;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct BehaviorOwner {
    pub entity: Entity,
    pub script_type_id: u64,
    pub attachment_identity: u64,
}

impl BehaviorOwner {
    pub const fn new(entity: Entity, script_type_id: u64, attachment_identity: u64) -> Self {
        Self {
            entity,
            script_type_id,
            attachment_identity,
        }
    }

    /// A stable offset that spreads owners over `tick_interval` steps. Instances of one prefab
    /// often have evenly spaced entity indices, so the identity is mixed before it is reduced.
    pub fn tick_phase(&self, tick_interval: u32) -> u32 {
        let mut mixed = u64::from(self.entity.index()) ^ self.script_type_id;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^= mixed >> 31;
        (mixed % u64::from(tick_interval.max(1))) as u32
    }
}

#[derive(Clone, Debug)]
pub struct BehaviorInstance {
    owner: BehaviorOwner,
    vm: BehaviorVm,
}

impl BehaviorInstance {
    pub fn new(owner: BehaviorOwner, vm: BehaviorVm) -> Self {
        Self { owner, vm }
    }

    pub fn owner(&self) -> BehaviorOwner {
        self.owner
    }

    pub fn vm(&self) -> &BehaviorVm {
        &self.vm
    }

    pub fn vm_mut(&mut self) -> &mut BehaviorVm {
        &mut self.vm
    }
}
