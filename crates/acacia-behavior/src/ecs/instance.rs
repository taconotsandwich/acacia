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
