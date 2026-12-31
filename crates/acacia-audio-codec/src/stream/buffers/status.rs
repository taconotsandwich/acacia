/// Aggregate encoded-clip buffering sampled at the latest decoder round.
/// Counts include separately buffered loop outros and source-graph streams.
/// External PCM writers and device input/output buffers are not included.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
