use super::*;
use crate::voice::fade::FadeInternal;
use acacia_audio_clock::clock::deadline::ScheduledTimeInternal;

use crate::mixer::voice_table::{ScheduledTable, VoiceTable};

impl MixerEngine {
    test_access! {
        pub(in crate::mixer::state) fn refresh_transition_times(&mut self, sample: u64) {
            for group in self.transitions.iter_mut().flatten() {
                if !group.stopping && group.fade_at.is_some() {
                    refresh(
                        group,
                        &self.active_voices,
                        &self.scheduled_voices,
                        sample,
                        self.output_sample_rate,
                    );
                } else if !group.stopping && group.bridge.is_some() {
                    super::bridge::refresh(group, &self.graph, sample);
                }
            }
        }
    }
}

pub(super) fn refresh(
    group: &mut VoiceTransition,
    active: &VoiceTable,
    scheduled: &ScheduledTable,
    now: u64,
    rate: u32,
) {
    let duration = u64::from(group.fade.duration_samples(rate));
    // Use one readiness decision for boundary selection and fade dispatch. A
    // worker priming between those steps must wait until the next render chunk.
    group.fade_ready = !group.waiting_for_data();
    if group.overlap && group.late_policy == crate::TransitionLatePolicy::WaitForReady {
        group.fade_ready &= active.free_slots() >= group.admission_count();
    }
    let mut at = group
        .voices
        .iter()
        .flatten()
        .filter_map(|voice| voice.start_at.as_ref())
        .map(acacia_audio_clock::ScheduledTime::dsp_sample)
        .max()
        .unwrap_or(group.at);
    for source in scheduled.slots().iter().flatten() {
        if group.old.contains(&source.voice.id) {
            at = at.max(source.dsp_sample());
        }
    }
    let sounding = group.old.iter().any(|id| {
        active.get(id).is_some_and(|voice| {
            voice
                .group_start
                .as_ref()
                .is_none_or(|gate| gate.sample().is_some())
        })
    });
    if group.overlap {
        at = at.max(now);
    } else if sounding && at <= now && group.fade_ready {
        at = now.saturating_add(duration);
    }
    group.at = at.saturating_add(group.bridge.as_ref().map_or(0, |bridge| bridge.remaining));
    group.fade_at = Some(if group.overlap {
        at
    } else {
        at.saturating_sub(duration).max(now)
    });
    group.progress.publish(
        if !group.start.primed() {
            crate::TransitionPhase::WaitingForData
        } else {
            crate::TransitionPhase::Scheduled
        },
        group.at,
    );
}

pub(super) fn freeze(group: &VoiceTransition, active: &VoiceTable, scheduled: &ScheduledTable) {
    // Once the outgoing fade renders, the entire replacement is committed.
    // Freeze every constraint, including a source that has not started yet.
    for time in group
        .voices
        .iter()
        .flatten()
        .filter_map(|voice| voice.start_at.as_ref())
        .chain(group.old.iter().filter_map(|id| {
            active
                .get(id)
                .or_else(|| {
                    scheduled
                        .slots()
                        .iter()
                        .flatten()
                        .find(|source| source.voice.id == *id)
                        .map(|source| &source.voice)
                })
                .and_then(|voice| voice.start_at.as_ref())
        }))
    {
        time.trigger();
    }
}
