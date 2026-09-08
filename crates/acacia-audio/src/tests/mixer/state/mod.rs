use super::*;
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
                .map(|b| b.mix_buffer.capacity())
                .collect(),
            active_voices_capacity: self.active_voices.capacity(),
            scheduled_voices_capacity: self.scheduled_voices.capacity(),
            decoded_capacity: self.render_scratch.decoded.capacity(),
            channel_matched_capacity: self.render_scratch.channel_matched.capacity(),
            processed_capacity: self.render_scratch.processed.capacity(),
        }
    }
}

include!("tests/basic.rs");
include!("tests/lifecycle.rs");
include!("tests/streaming.rs");
include!("tests/fixed_capacity.rs");
include!("tests/allocation.rs");

#[cfg(all(feature = "wav", not(target_arch = "wasm32")))]
#[path = "tests/realtime.rs"]
mod realtime;
