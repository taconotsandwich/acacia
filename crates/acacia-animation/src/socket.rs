use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{Entity, Resource};
use acacia_ecs::transform3d::GlobalTransform3D;

use crate::skeleton::{BoneTransform, Skeleton};

#[derive(Default)]
pub struct SocketAttachmentCache {
    pub(crate) sources: HashMap<Entity, SocketAttachmentSource>,
}

impl Resource for SocketAttachmentCache {}

#[derive(Clone)]
pub(crate) struct SocketAttachmentSource {
    pub(crate) skeleton: Arc<Skeleton>,
    pub(crate) pose: Vec<BoneTransform>,
    pub(crate) global: GlobalTransform3D,
}
