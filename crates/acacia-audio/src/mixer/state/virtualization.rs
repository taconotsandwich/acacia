use super::*;

impl MixerEngine {
    pub(super) fn select_physical_voices(&mut self, sample: u64) {
        self.voice_ranking.clear();
        for (index, voice) in self.active_voices.slots().iter().enumerate() {
            let Some(voice) = voice else { continue };
            if voice
                .group_start
                .as_ref()
                .is_some_and(|group| group.sample().is_none())
            {
                continue;
            }
            let attenuation = voice.spatial.as_ref().map_or(1.0, |spatial| {
                let direction = self.listener.position - spatial.position;
                spatial.attenuation_model.evaluate(
                    direction.length(),
                    spatial.min_distance,
                    spatial.max_distance,
                ) * spatial.cone.map_or(1.0, |cone| cone.gain(direction))
            });
            let volume = voice.volume_fade.current
                * voice.gain_automation.value_at(sample).unwrap_or(1.0)
                * attenuation;
            let score = if voice.state == VoiceState::Paused || self.graph.paused(voice.bus) {
                f32::NEG_INFINITY
            } else {
                crate::voice::scoring::priority_score(voice.priority, volume)
            };
            self.voice_ranking.push((index, score));
        }
        // Fixed storage and an explicit slot tie-break keep arbitration deterministic
        // without allocating on the render thread.
        self.voice_ranking
            .sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        self.voice_ranking.truncate(self.spatial_voices.len());

        for spatial in &mut self.spatial_voices {
            if spatial.voice.is_some_and(|id| {
                !self.voice_ranking.iter().any(|(slot, _)| {
                    self.active_voices.slots()[*slot]
                        .as_ref()
                        .is_some_and(|voice| voice.id == id)
                })
            }) {
                spatial.reset();
            }
        }
        for voice in self.active_voices.slots_mut().iter_mut().flatten() {
            voice.physical_slot = None;
        }
        for &(index, _) in &self.voice_ranking {
            let voice = self.active_voices.slots_mut()[index]
                .as_mut()
                .expect("ranked voice");
            let slot = self
                .spatial_voices
                .iter()
                .position(|spatial| spatial.voice == Some(voice.id))
                .or_else(|| {
                    self.spatial_voices
                        .iter()
                        .position(|spatial| spatial.voice.is_none())
                })
                .expect("one spatial slot per physical voice");
            self.spatial_voices[slot].bind(voice.id);
            voice.physical_slot = Some(slot);
        }
    }

    pub(super) fn physical_headroom(&self) -> usize {
        self.spatial_voices
            .len()
            .saturating_sub(self.active_voices.slots().iter().flatten().count())
    }
}

#[cfg(test)]
#[path = "../../tests/mixer/virtualization.rs"]
mod tests;
