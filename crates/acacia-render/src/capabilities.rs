use acacia_ecs::Resource;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MultiviewSupport(pub bool);

impl Resource for MultiviewSupport {}
