use acacia_audio_clock::Fade;
use acacia_audio_core::RenderLimits;
use acacia_audio_core::{BusId, VoiceId};
use acacia_audio_mixer::command::{AudioCommand, VoiceStart};
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::mixer::state::scratch::RenderScratch;
use acacia_audio_spatial::PreparedSpatialParams as SpatialParams;
use acacia_audio_voice::voice::monitor::VoiceMonitorInternal;
use acacia_audio_voice::voice::source::{VoiceSource, VoiceState};
use acacia_audio_voice::voice::stream::StreamingVoiceProducerInternal;
use std::sync::Arc;

#[derive(Debug, PartialEq, Eq)]
struct RenderScratchStats {
    bus_buffer_capacities: Vec<usize>,
    active_voices_capacity: usize,
    scheduled_voices_capacity: usize,
    decoded_capacity: usize,
    channel_matched_capacity: usize,
    processed_capacity: usize,
}

trait MixerScratchTest {
    fn render_scratch_stats(&self) -> RenderScratchStats;
}

impl MixerScratchTest for acacia_audio_mixer::mixer::state::MixerEngine {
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
