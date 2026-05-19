use acacia_ecs::Resource;

/// A pending blit (texture copy) from source to destination.
pub struct PendingBlit {
    /// Source texture handle (as raw u64).
    pub src: u64,
    /// Destination render texture handle (as raw u64).
    pub dst: u64,
}

/// Queue of pending blits to be executed by the render system.
#[derive(Default)]
pub struct BlitQueue {
    pending: Vec<PendingBlit>,
}

impl Resource for BlitQueue {}

impl BlitQueue {
    pub fn new() -> Self {
        Self {
            pending: Vec::new(),
        }
    }

    pub fn push(&mut self, blit: PendingBlit) {
        self.pending.push(blit);
    }

    /// Drain all pending blits for processing.
    pub fn drain(&mut self) -> std::vec::Drain<'_, PendingBlit> {
        self.pending.drain(..)
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}
