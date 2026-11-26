use super::*;

impl MixerEngine {
    pub(super) fn prepare_groups(&mut self, sample: u64, render_frame: u64) {
        for voice in self.active_voices.slots().iter().flatten().chain(
            self.scheduled_voices
                .slots()
                .iter()
                .flatten()
                .map(|entry| &entry.voice),
        ) {
            if let Some(group) = &voice.group_start {
                group.before_frame(render_frame);
            }
        }
        let mut removed = 0;
        for slot in self.active_voices.slots_mut() {
            if slot.as_ref().is_some_and(|voice| {
                voice
                    .group_start
                    .as_ref()
                    .is_some_and(|group| group.cancelled())
            }) {
                let voice = slot.take().expect("cancelled group member");
                voice.report(
                    acacia_audio_voice::voice::monitor::PlaybackState::Stopped,
                    sample,
                );
                self.reclaimer.defer(Reclaim::Voice(voice));
                removed += 1;
            }
        }
        self.active_voices.record_removed_slots(removed);
        let mut scheduled = [None; crate::mixer::voice_table::MAX_PHYSICAL_VOICES];
        for (slot, voice) in
            scheduled
                .iter_mut()
                .zip(
                    self.scheduled_voices
                        .slots()
                        .iter()
                        .flatten()
                        .filter(|entry| {
                            entry
                                .voice
                                .group_start
                                .as_ref()
                                .is_some_and(|group| group.cancelled())
                        }),
                )
        {
            *slot = Some(voice.voice.id);
        }
        for id in scheduled.into_iter().flatten() {
            if let Some(entry) = self.scheduled_voices.take(&id) {
                entry.voice.report(
                    acacia_audio_voice::voice::monitor::PlaybackState::Stopped,
                    sample,
                );
                self.reclaimer.defer(Reclaim::Voice(entry.voice));
            }
        }
        // Complete this pass before rendering any member. A worker may prime a
        // stream during the pass; every member then sees the same latched start.
        for voice in self.active_voices.slots().iter().flatten() {
            if let Some(group) = &voice.group_start {
                group.prepare(sample, render_frame);
            }
        }
    }
}
