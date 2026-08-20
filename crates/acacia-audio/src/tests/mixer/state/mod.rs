#[derive(Debug, PartialEq, Eq)]
struct RenderScratchStats {
    bus_buffer_capacities: Vec<usize>,
    active_voices_capacity: usize,
    scheduled_voices_capacity: usize,
    voice_ids_capacity: usize,
    finished_voices_capacity: usize,
    decoded_capacity: usize,
    resampled_capacity: usize,
    channel_matched_capacity: usize,
    processed_capacity: usize,
}

impl super::AudioMixerState {
    fn render_scratch_stats(&self) -> RenderScratchStats {
        RenderScratchStats {
            bus_buffer_capacities: self.buses.iter().map(|b| b.mix_buffer.capacity()).collect(),
            active_voices_capacity: self.active_voices.capacity(),
            scheduled_voices_capacity: self.scheduled_voices.capacity(),
            voice_ids_capacity: self.render_scratch.voice_ids.capacity(),
            finished_voices_capacity: self.render_scratch.finished_voices.capacity(),
            decoded_capacity: self.render_scratch.decoded.capacity(),
            resampled_capacity: self.render_scratch.resampled.capacity(),
            channel_matched_capacity: self.render_scratch.channel_matched.capacity(),
            processed_capacity: self.render_scratch.processed.capacity(),
        }
    }
}

include!("tests/basic.rs");
include!("tests/lifecycle.rs");
