use super::*;

fn running(group: &VoiceTransition, graph: &BusGraph) -> bool {
    group
        .voices
        .iter()
        .flatten()
        .next()
        .is_some_and(|voice| voice.state != VoiceState::Paused && !graph.paused(voice.bus))
}

pub(super) fn refresh(group: &mut VoiceTransition, graph: &BusGraph, sample: u64) {
    let playing = running(group, graph);
    let bridge = group.bridge.as_mut().expect("bridge transition");
    if let Some(previous) = bridge.last_sample {
        if bridge.running {
            bridge.remaining = bridge
                .remaining
                .saturating_sub(sample.saturating_sub(previous));
        }
        bridge.last_sample = Some(sample);
    }
    bridge.running = playing;
    group.at = sample.saturating_add(bridge.remaining);
    group.progress.update_destination(group.at);
}

impl MixerEngine {
    /// Start the prepared bridge, then wait for its audible duration and the
    /// destination's admission before handing final insertion back to the caller.
    pub(super) fn prepare_bridge_destination(&mut self, index: usize, sample: u64) -> bool {
        let mut group = self.transitions[index].take().expect("bridge transition");
        let ready = self.prepare_bridge_inner(&mut group, sample);
        self.transitions[index] = Some(group);
        ready
    }

    fn prepare_bridge_inner(&mut self, group: &mut VoiceTransition, sample: u64) -> bool {
        let playing = running(group, &self.graph);
        let bridge = group.bridge.as_mut().expect("bridge transition");
        let free = self
            .active_voices
            .slots()
            .iter()
            .filter(|slot| slot.is_none())
            .count();
        if bridge.last_sample.is_none() {
            if !bridge.start.primed() || free == 0 {
                return false;
            }
            let mut voice = group.voices[bridge.slot]
                .take()
                .expect("prepared bridge voice");
            voice.group_start = Some(Arc::clone(&bridge.start));
            bridge.last_sample = Some(sample);
            bridge.running = playing;
            group.at = sample.saturating_add(bridge.remaining);
            group.progress.update_destination(group.at);
            self.insert_active(voice, sample);
            return false;
        }
        if bridge.remaining != 0 || !playing {
            return false;
        }
        let ready = group.start.primed() || group.start.cancelled();
        let capacity = free >= group.voices.iter().flatten().count();
        if !bridge.fading
            && (group.late_policy == crate::TransitionLatePolicy::KeepDeadline
                || (ready && capacity))
        {
            bridge.fading = true;
            if let Some(voice) = self.active_voices.get_mut(&bridge.voice) {
                voice.transition_out = true;
                voice.seek_ramp = FadeState::new_transition(
                    voice.seek_ramp.current,
                    0.0,
                    group.fade.duration_samples(self.output_sample_rate),
                    group.fade.shape,
                );
            }
        }
        ready && capacity
    }
}
