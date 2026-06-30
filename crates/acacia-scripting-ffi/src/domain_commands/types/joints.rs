use acacia_core::Entity;
use acacia_scripting_core::FfiJoint;

#[derive(Debug)]
pub enum JointCommand {
    SetJoint { entity: Entity, data: FfiJoint },
    RemoveJoint { entity: Entity },
}
