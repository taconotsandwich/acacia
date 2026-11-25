use acacia_audio_clock::clock::deadline::ScheduledTimeInternal;

use acacia_audio_voice::stream::diagnostics::AudioDiagnosticsInternal;

use super::*;
use crate::command::{AudioCommand, VoiceTransition};
use acacia_audio_clock::Fade;
use acacia_audio_clock::FadeInternal;
use acacia_audio_voice::voice::monitor::PlaybackState;
#[cfg(feature = "test-support")]
pub mod bridge;
#[cfg(not(feature = "test-support"))]
mod bridge;
#[cfg(feature = "test-support")]
pub mod timing;
#[cfg(not(feature = "test-support"))]
mod timing;

impl MixerEngine {
    pub(super) fn install_transition(&mut self, mut group: Box<VoiceTransition>) {
        let now = self.clock.current_samples();
        if group.progress.cancellation_won() {
            group.report(PlaybackState::Stopped, now);
            self.reclaimer
                .defer(Reclaim::Command(AudioCommand::TransitionGroup(group)));
            return;
        }
        let mut restoring = false;
        // A newer seek supersedes a queued seek and inherits the original
        // sounding voices. Neither replacement group has rendered yet.
        for slot in &mut self.transitions {
            if slot
                .as_ref()
                .is_some_and(|previous| group.old.iter().any(|id| previous.contains(*id)))
            {
                let mut previous = slot.take().expect("matched transition");
                restoring = previous.fade_at.is_none();
                std::mem::swap(&mut group.old, &mut previous.old);
                previous.report(PlaybackState::Stopped, now);
                self.reclaimer
                    .defer(Reclaim::Command(AudioCommand::TransitionGroup(previous)));
                break;
            }
        }
        let pending: usize = self
            .transitions
            .iter()
            .flatten()
            .map(|group| group.voices.iter().flatten().count())
            .sum();
        let index = self
            .transitions
            .iter()
            .position(Option::is_none)
            .filter(|_| pending + group.voices.len() <= self.active_voices.slots().len());
        let Some(index) = index else {
            group.report(PlaybackState::Rejected, now);
            self.diagnostics.reject_voice();
            if !group.overlap {
                for &id in &group.old {
                    self.stop_voice(id, Fade::NONE, now);
                }
            }
            self.reclaimer
                .defer(Reclaim::Command(AudioCommand::TransitionGroup(group)));
            return;
        };
        for voice in group.voices.iter_mut().flatten() {
            if let Some(victim) = voice.evicted_voice.take() {
                self.evict_voice(victim, now);
            }
        }
        let duration = group.fade.duration_samples(self.output_sample_rate);
        timing::refresh(
            &mut group,
            &self.active_voices,
            &self.scheduled_voices,
            now,
            self.output_sample_rate,
        );
        if restoring && (group.fade_at.is_some_and(|at| at > now) || !group.fade_ready) {
            for id in &group.old {
                if let Some(voice) = self.active_voices.get_mut(id) {
                    voice.transition_out = false;
                    voice.seek_ramp = FadeState::new_transition(
                        voice.seek_ramp.current,
                        1.0,
                        duration,
                        group.fade.shape,
                    );
                }
            }
        }
        group.report(PlaybackState::Scheduled, now);
        self.transitions[index] = Some(group);
    }

    pub(super) fn next_transition_sample(&self, now: u64) -> Option<u64> {
        self.transitions
            .iter()
            .flatten()
            .filter(|group| !group.stopping)
            .flat_map(|group| {
                std::iter::once(group.at).chain(group.fade_at).chain(
                    group.voices.iter().flatten().filter_map(|voice| {
                        voice
                            .pending_stop
                            .as_ref()
                            .filter(|stop| !stop.started)
                            .map(|stop| stop.at.dsp_sample())
                    }),
                )
            })
            .filter(|sample| *sample > now)
            .min()
    }
    test_access! {

        pub(super) fn apply_transitions_at(&mut self, sample: u64) {
            for index in 0..self.transitions.len() {
                let free_slots = self.active_voices.free_slots();
                let Some(group) = self.transitions[index].as_mut() else {
                    continue;
                };
                if group.progress.cancellation_won() {
                    let group = self.transitions[index]
                        .take()
                        .expect("cancelled transition");
                    group.report(PlaybackState::Stopped, sample);
                    self.reclaimer
                        .defer(Reclaim::Command(AudioCommand::TransitionGroup(group)));
                    continue;
                }
                if group.stopping {
                    continue;
                }
                if let Some((id, stop)) = group.voices.iter().flatten().find_map(|voice| {
                    voice
                        .pending_stop
                        .as_ref()
                        .filter(|stop| !stop.started && stop.at.dsp_sample() <= sample)
                        .map(|stop| {
                            stop.at.trigger();
                            (voice.id, stop.fade)
                        })
                }) {
                    self.stop_transition(id, stop, sample);
                    continue;
                }
                if group.fade_at.is_some() && !group.fade_ready {
                    continue;
                }
                let capacity_ready = !group.overlap || free_slots >= group.admission_count();
                if !capacity_ready && group.late_policy == crate::TransitionLatePolicy::WaitForReady {
                    continue;
                }
                if group.fade_at.is_some_and(|at| at <= sample) {
                    if !group.progress.commit_fade(sample, group.at) {
                        continue;
                    }
                    timing::freeze(group, &self.active_voices, &self.scheduled_voices);
                    group.fade_at = None;
                    let mut duration = group.fade.duration_samples(self.output_sample_rate);
                    if !group.overlap {
                        duration = duration
                            .min(group.at.saturating_sub(sample).min(u64::from(u32::MAX)) as u32);
                    }
                    for id in &group.old {
                        if let Some(voice) = self.active_voices.get_mut(id) {
                            if group.overlap
                                && let Some(start) = &voice.group_start
                            {
                                // An inaudible source must not start later as a
                                // retiring tail when its decoder finally primes.
                                start.cancel();
                            }
                            voice.seek_ramp = FadeState::new_transition(
                                voice.seek_ramp.current,
                                0.0,
                                duration,
                                group.fade.shape,
                            );
                            voice.transition_out = group.overlap;
                        }
                    }
                }
                if group.bridge.is_some()
                    && group.fade_at.is_none()
                    && !self.prepare_bridge_destination(index, sample)
                {
                    continue;
                }
                let group = self.transitions[index]
                    .as_mut()
                    .expect("pending transition");
                if sample < group.at || !capacity_ready {
                    continue;
                }
                if !group.start.primed() && !group.start.cancelled() {
                    continue;
                }
                let mut group = self.transitions[index].take().expect("ready transition");
                if !group.overlap {
                    for &id in &group.old {
                        self.stop_voice(id, Fade::NONE, sample);
                    }
                }
                if group.start.cancelled() {
                    group.report(PlaybackState::Stopped, sample);
                } else {
                    for voice in &mut group.voices {
                        let Some(mut voice) = voice.take() else {
                            continue;
                        };
                        voice.group_start = Some(Arc::clone(&group.start));
                        self.insert_active(voice, sample);
                    }
                }
                self.reclaimer
                    .defer(Reclaim::Command(AudioCommand::TransitionGroup(group)));
            }
        }
    }

    pub(super) fn transition_reclaims(&self, id: VoiceId) -> usize {
        self.transitions
            .iter()
            .flatten()
            .find(|group| group.contains(id))
            .map_or(2, |group| group.old.len() + 1)
    }

    pub(super) fn finish_transition_stops(&mut self, sample: u64) {
        for slot in &mut self.transitions {
            let finished = slot.as_ref().is_some_and(|group| {
                group.stopping
                    && !group.old.iter().any(|id| {
                        self.active_voices
                            .slots()
                            .iter()
                            .flatten()
                            .any(|voice| voice.id == *id)
                    })
            });
            if finished {
                let group = slot.take().expect("finished transition stop");
                group.report(PlaybackState::Stopped, sample);
                self.reclaimer
                    .defer(Reclaim::Command(AudioCommand::TransitionGroup(group)));
            }
        }
    }

    pub(super) fn stop_transition(&mut self, id: VoiceId, fade: Fade, sample: u64) -> bool {
        let Some(index) = self
            .transitions
            .iter()
            .position(|group| group.as_ref().is_some_and(|group| group.contains(id)))
        else {
            return false;
        };
        let mut group = self.transitions[index].take().expect("matched transition");
        if group.progress.cancellation_won() {
            // Cancellation has restored the old voices on the controller.
            // A queued stop or capacity steal now owns only the replacement.
            group.report(PlaybackState::Stopped, sample);
            self.reclaimer
                .defer(Reclaim::Command(AudioCommand::TransitionGroup(group)));
            return true;
        }
        if group.stopping {
            self.transitions[index] = Some(group);
            return true;
        }
        for &old in &group.old {
            self.stop_voice(old, fade, sample);
        }
        if fade.duration_samples(self.output_sample_rate) > 0
            && group.old.iter().any(|id| {
                self.active_voices
                    .slots()
                    .iter()
                    .flatten()
                    .any(|voice| voice.id == *id)
            })
        {
            group.stopping = true;
            group.start.cancel();
            group.report(PlaybackState::Stopping, sample);
            self.transitions[index] = Some(group);
            return true;
        }
        group.report(PlaybackState::Stopped, sample);
        self.reclaimer
            .defer(Reclaim::Command(AudioCommand::TransitionGroup(group)));
        true
    }

    pub(super) fn pause_transition_sources(&mut self, id: VoiceId, paused: bool) {
        let Some(group) = self
            .transitions
            .iter()
            .flatten()
            .find(|group| group.contains(id))
        else {
            return;
        };
        for &old in &group.old {
            let voice = self.active_voices.get_mut(&old).or_else(|| {
                self.scheduled_voices
                    .get_mut(&old)
                    .map(|entry| &mut entry.voice)
            });
            if let Some(voice) = voice.filter(|voice| voice.state != VoiceState::Stopping) {
                voice.state = if paused {
                    VoiceState::Paused
                } else {
                    VoiceState::Playing
                };
                voice.report(
                    if paused {
                        PlaybackState::Paused
                    } else {
                        PlaybackState::Playing
                    },
                    self.clock.current_samples(),
                );
            }
        }
    }
}
