/// Aggregate encoded-clip buffering sampled at the latest decoder round.
/// Counts include separately buffered loop outros and source-graph streams.
/// External PCM writers and device input/output buffers are not included.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioStreamBufferStatus {
    pub active_decoders: u32,
    /// Decoders waiting for unread PCM to drain or a handoff acknowledgement.
    pub pending_decoders: u32,
    pub buffered_frames: u64,
    /// Sum of producer ring capacities, in each source's own sample frames.
    pub capacity_frames: u64,
    pub requested_capacity_frames: u64,
    /// Cumulative decoder refills that published new PCM.
    pub refill_count: u64,
    /// Cumulative source frames decoded. Seeking does not reset this counter.
    pub decoded_frames: u64,
}

impl AudioStreamBufferStatus {
    /// Replaces [`Self::active_decoders`].
    pub fn with_active_decoders(mut self, active_decoders: u32) -> Self {
        self.active_decoders = active_decoders;
        self
    }

    /// Replaces [`Self::pending_decoders`].
    pub fn with_pending_decoders(mut self, pending_decoders: u32) -> Self {
        self.pending_decoders = pending_decoders;
        self
    }

    /// Replaces [`Self::buffered_frames`].
    pub fn with_buffered_frames(mut self, buffered_frames: u64) -> Self {
        self.buffered_frames = buffered_frames;
        self
    }

    /// Replaces [`Self::capacity_frames`].
    pub fn with_capacity_frames(mut self, capacity_frames: u64) -> Self {
        self.capacity_frames = capacity_frames;
        self
    }

    /// Replaces [`Self::requested_capacity_frames`].
    pub fn with_requested_capacity_frames(mut self, requested_capacity_frames: u64) -> Self {
        self.requested_capacity_frames = requested_capacity_frames;
        self
    }

    /// Replaces [`Self::refill_count`].
    pub fn with_refill_count(mut self, refill_count: u64) -> Self {
        self.refill_count = refill_count;
        self
    }

    /// Replaces [`Self::decoded_frames`].
    pub fn with_decoded_frames(mut self, decoded_frames: u64) -> Self {
        self.decoded_frames = decoded_frames;
        self
    }
}
