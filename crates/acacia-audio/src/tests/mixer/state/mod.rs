use super::*;
use crate::PreparedSpatialParams as SpatialParams;
use crate::command::{AudioCommand, VoiceStart};
use crate::voice::fade::Fade;
use crate::voice::source::VoiceSource;

#[derive(Debug, PartialEq, Eq)]
struct RenderScratchStats {
    bus_buffer_capacities: Vec<usize>,
    active_voices_capacity: usize,
    scheduled_voices_capacity: usize,
    decoded_capacity: usize,
    channel_matched_capacity: usize,
    processed_capacity: usize,
}

impl super::MixerEngine {
    fn render_scratch_stats(&self) -> RenderScratchStats {
        RenderScratchStats {
            bus_buffer_capacities: self
                .graph
                .buses
                .iter()
                .map(|b| b.mix_buffer.len())
                .collect(),
            active_voices_capacity: self.active_voices.capacity(),
            scheduled_voices_capacity: self.scheduled_voices.capacity(),
            decoded_capacity: self.render_scratch.decoded.capacity(),
            channel_matched_capacity: self.render_scratch.channel_matched.capacity(),
            processed_capacity: self.render_scratch.processed.capacity(),
        }
    }
}

include!("basic.rs");
include!("lifecycle.rs");
include!("streaming.rs");
include!("fixed_capacity.rs");
include!("allocation.rs");
include!("playhead.rs");
include!("stream_playhead.rs");
include!("stop_at.rs");

mod automation;
mod groups;
mod memory;
mod time_stretch;

#[cfg(all(feature = "wav", not(target_arch = "wasm32")))]
mod realtime;
