use acacia_ecs::Resource;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MultiviewSupport(pub u32);

impl Resource for MultiviewSupport {}
