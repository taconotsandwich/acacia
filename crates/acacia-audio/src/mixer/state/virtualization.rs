use super::*;

impl MixerEngine {
    pub(super) fn select_physical_voices(&mut self, sample: u64) {
        self.voice_ranking.clear();
        for (index, voice) in self.active_voices.slots().iter().enumerate() {
            let Some(voice) = voice else { continue };
            if voice.preset_pending
                || voice
                    .group_start
                    .as_ref()
                    .is_some_and(|group| group.sample().is_none())
            {
                continue;
            }
            let volume = voice.audibility(&self.listeners, sample);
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
            if let Some(id) = spatial.voice.filter(|id| {
                !self.voice_ranking.iter().any(|(slot, _)| {
                    self.active_voices.slots()[*slot]
                        .as_ref()
                        .is_some_and(|voice| voice.id == *id)
                })
            }) {
                if let Some(voice) = self.active_voices.get_mut(&id) {
                    voice.discard_virtual_history();
                }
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
}

impl ActiveVoice {
    /// Gain this voice reaches the listeners with at `sample`, from its own
    /// fade, automation, and listener attenuation. Bus gains are not included.
    pub(super) fn audibility(&self, listeners: &ListenerSet, sample: u64) -> f32 {
        self.volume_fade.current
            * self.gain_automation.value_at(sample).unwrap_or(1.0)
            * self.attenuation(listeners)
    }

    pub(super) fn attenuation(&self, listeners: &ListenerSet) -> f32 {
        let ambient_gain = if self.ambisonic.is_some() {
            listeners
                .select(self.listeners, glam::Vec3::ZERO)
                .iter()
                .map(|(_, listener, weight)| f64::from(weight) * f64::from(listener.volume))
                .sum::<f64>()
                .min(f64::from(f32::MAX)) as f32
        } else {
            1.0
        };
        self.spatial.as_ref().map_or(ambient_gain, |spatial| {
            let routed = self.paths.listeners(listeners);
            routed
                .as_ref()
                .unwrap_or(listeners)
                .select(self.listeners, spatial.position)
                .gain(spatial)
        })
    }

    fn discard_virtual_history(&mut self) {
        // Virtual voices advance their source and controls, but skip inserts and
        // spatial processing. Discard that history rather than replaying it at
        // a later source position when this voice becomes audible again.
        self.effects.reset();
        if let Some(ambisonic) = &mut self.ambisonic {
            ambisonic.reset();
        }
        if let Some(spatializer) = &mut self.spatializer {
            spatializer.reset();
        }
        self.tail_remaining = self.tail_remaining.map(|_| 0);
        self.effect_tail = 0;
        self.compensation_tail = 0;
        // A starving replacement may never write into the same physical slot.
        // Invalidate the old route even when its buffer still has our voice ID.
        self.routing_epoch = self.routing_epoch.wrapping_add(1);
    }
}

#[cfg(test)]
#[path = "../../tests/mixer/virtualization.rs"]
mod tests;
