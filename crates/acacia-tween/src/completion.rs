use crate::id::TweenId;
use acacia_core::Entity;
use acacia_ecs::event::Event;

/// Native lifecycle notification, emitted for every successful root completion.
/// Managed observer delivery has separate ownership; its callback_id is zero here.
#[derive(Clone, Copy, Debug)]
pub struct TweenCompleted {
    pub tween_id: TweenId,
    pub entity: Entity,
    pub callback_id: u64,
}
impl Event for TweenCompleted {}
