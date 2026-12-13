#[cfg(feature = "runtime-render")]
use std::collections::HashMap;
#[cfg(feature = "runtime-render")]
use std::sync::Arc;

#[cfg(feature = "runtime-render")]
use acacia_core::Entity;
use acacia_core::Resource;
#[cfg(feature = "runtime-render")]
use acacia_ecs::transform3d::GlobalTransform3D;

#[cfg(feature = "runtime-render")]
use crate::skeleton::{BoneTransform, Skeleton};

#[derive(Default)]
pub struct SocketAttachmentCache {
    #[cfg(feature = "runtime-render")]
    pub(crate) sources: HashMap<Entity, SocketAttachmentSource>,
}

impl Resource for SocketAttachmentCache {}

#[cfg(feature = "runtime-render")]
#[derive(Clone)]
pub(crate) struct SocketAttachmentSource {
    pub(crate) skeleton: Arc<Skeleton>,
    pub(crate) pose: Vec<BoneTransform>,
    pub(crate) global: GlobalTransform3D,
}
