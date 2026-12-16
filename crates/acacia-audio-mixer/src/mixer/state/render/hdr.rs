use super::*;

use crate::mixer::graph::hdr::{fade_after, hop_ends};

impl MixerEngine {
    /// Voices mix one at a time, so the windows read every voice's level here,
    /// before the first voice reaches a bus.
    pub(super) fn prepare_hdr(&mut self, frames: usize, sample_rate: u32, sample: u64) {
        if !self.graph.hdr.active() {
            return;
        }
        self.graph.hdr.begin_chunk(frames);
        for voice in self.active_voices.slots().iter().flatten() {
            if voice.physical_slot.is_some()
                && !matches!(voice.state, AudioPlaybackState::Paused | AudioPlaybackState::Inactive)
                && !self.graph.paused(voice.bus)
            {
                let bus = self.graph.layout.index(voice.bus).unwrap_or(0);
                let attenuation = voice.attenuation(&self.listeners);
                for (hop, end) in hop_ends(frames) {
                    let level = attenuation * voice.control_gain(sample, end);
                    self.graph.hdr.observe(bus, hop, level);
                }
            }
        }
        self.graph.finish_hdr_chunk(sample, frames, sample_rate);
    }
}

impl ActiveVoice {
    /// The voice's control gain `frames` into the chunk. Clip content and
    /// volume modulators are not part of it.
    fn control_gain(&self, sample: u64, frames: usize) -> f32 {
        let last = sample.saturating_add(frames as u64 - 1);
        self.gain_automation.value_at(last).unwrap_or(1.0)
            * fade_after(&self.volume_fade, frames)
            * fade_after(&self.fade, frames)
            * fade_after(&self.seek_ramp, frames)
            * fade_after(&self.ducking_fade, frames)
    }
}

#[cfg(test)]
#[path = "../../../tests/mixer/state/render/hdr.rs"]
mod tests;
