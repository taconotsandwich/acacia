use crate::id::TweenId;
use acacia_core::Entity;
use acacia_ecs::Resource;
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

/// Parallel FFI completion record. The script bridge drains these via
/// `acacia_tween_drain_completions` and dispatches the matching managed
/// callback by `callback_id`.
#[derive(Clone, Copy, Debug)]
pub struct TweenCompletedFfiEntry {
    pub tween_id_index: u32,
    pub tween_id_generation: u32,
    pub entity_bits: u64,
    pub callback_id: u64,
    /// One invokes the callback; zero releases it without invocation.
    pub invoke: u8,
    pub value_shape: u8,
    pub value: [f32; 4],
}

/// World-side queue of completed-tween records exposed to FFI. The tween system
/// queues retained markers, terminal observers, and delegate releases. The FFI
/// drain copies entries out in FIFO order without shifting the remaining tail.
#[derive(Default)]
pub struct CompletionQueueFfi {
    pub pending: std::collections::VecDeque<TweenCompletedFfiEntry>,
}

impl Resource for CompletionQueueFfi {}
