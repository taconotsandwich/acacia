use super::runtime::AudioEvents;
use super::{instance::EventInstance, instance::EventState};
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::BeatClock;
use acacia_audio_clock::BeatNotice;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioClip, AudioError};
use acacia_audio_device::AudioConcurrencyPlayback;
use acacia_audio_device::notices::{
    AudioBarEvent, AudioBeatEvent, AudioEventStoppedNotice, AudioMarkerNotice, AudioSubdivisionEvent, PendingNotice,
};
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_device::{AudioMixer, AudioState};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::{ToGlam, ToScript};
use acacia_loader::Handle;

impl AudioEvents {
    pub fn update(
        &mut self,
        audio: &mut AudioState,
        mixer: &mut AudioMixer,
        beat: &mut BeatClock,
        mut resolve_clip: impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
        mut resolve_event: impl FnMut(&str) -> Result<Handle<acacia_audio_event_model::AudioEvent>, AudioError>,
        mut resolve_snapshot: impl FnMut(
            &str,
        )
            -> Result<Handle<acacia_audio_mixer::event::snapshot::AudioSnapshot>, AudioError>,
    ) {
        let banks = audio.banks().clone();
        let mut resolve_clip = |path: &str| banks.resolve(path).unwrap_or_else(|| resolve_clip(path));
        let mut resolve_event = |path: &str| banks.resolve(path).unwrap_or_else(|| resolve_event(path));
        let mut resolve_snapshot = |path: &str| banks.resolve(path).unwrap_or_else(|| resolve_snapshot(path));
        assert!(
            self.concurrency.is_same(audio.concurrency_internal()),
            "AudioEvents must update with its owning AudioState"
        );
        if !self.retired_definitions.is_empty() {
            let mut count = 0;
            for id in self.notices.pending_marker_events() {
                self.pending_markers[count] = id;
                count += 1;
            }
            let pending = &mut self.pending_markers[..count];
            pending.sort_unstable();
            self.retired_definitions
                .retain(|id, _| pending.binary_search(id).is_ok());
        }
        let sample = beat.clock_sample();
        self.refresh_ducking(sample, beat.sample_rate());
        let rate = f64::from(beat.sample_rate());
        let seconds = self
            .last_sample
            .map_or(0.0, |last| sample.saturating_sub(last) as f64 / rate);
        self.last_sample = Some(sample);
        for global in self.globals.values_mut() {
            global.value.advance(seconds as f32);
        }
        let previous_dropped = self.beat_tracker.dropped_notices();
        for notice in self.beat_tracker.poll(beat) {
            self.notices.push(match notice {
                BeatNotice::Beat {
                    beat,
                    bar,
                    beat_in_bar,
                    dsp_sample,
                } => PendingNotice::Beat(AudioBeatEvent {
                    beat,
                    bar,
                    beat_in_bar,
                    dsp_sample,
                }),
                BeatNotice::Bar { bar, dsp_sample } => PendingNotice::Bar(AudioBarEvent { bar, dsp_sample }),
                BeatNotice::Subdivision {
                    quantization,
                    index,
                    bar,
                    beat,
                    dsp_sample,
                } => PendingNotice::Subdivision(AudioSubdivisionEvent {
                    quantization,
                    index,
                    bar,
                    beat,
                    dsp_sample,
                }),
            });
        }
        self.notices.record_dropped(
            self.beat_tracker
                .dropped_notices()
                .saturating_sub(previous_dropped)
                .saturating_mul(2),
        );
        let mut cursor = AudioEventId::from_raw(0);
        let mut tick = super::tick::EventTick {
            audio,
            mixer,
            beat,
            resolve_clip: &mut resolve_clip,
            resolve_event: &mut resolve_event,
            resolve_snapshot: &mut resolve_snapshot,
            action_budget: 1024,
        };
        // IDs increase across child creation. Walking the table visits the
        // original instances before new children, each exactly once.
        loop {
            let Some(id) = self.instances.range_from(&cursor).next().map(|(id, _)| *id) else {
                break;
            };
            cursor = AudioEventId::from_raw(id.raw() + 1);
            let Some(mut instance) = self.instances.remove(&id) else {
                continue;
            };
            self.update_concurrency_member(id, &mut instance);
            self.updating += 1;
            let result = self.tick_instance(id, &mut instance, &mut tick);
            if let Err(error) = result
                && !matches!(error, AudioError::CommandQueueFull | AudioError::NoVoiceSlot)
            {
                if let Some(observation) = instance
                    .last_transition
                    .as_mut()
                    .filter(|observation| observation.progress.is_none())
                {
                    observation.status.phase =
                        acacia_audio_mixer::event::transition_status::AudioTransitionPhase::Rejected;
                }
                instance.error = Some(error.to_string());
                instance.state = EventState::Stopping;
                instance.stop_fade = AudioFade::IMMEDIATE;
                if let Some(child) = instance.nested.children.current {
                    let _ = self.stop(child, AudioFade::IMMEDIATE);
                }
            }
            self.updating -= 1;
            self.store_updated(id, instance);
        }
        let mut cursor = AudioEventId::from_raw(self.next_id);
        // Descendants were created after their parents; project their final
        // states upward before refreshing the next earlier parent.
        loop {
            let Some(id) = self
                .instances
                .range_before(&cursor)
                .rev()
                .find_map(|(id, instance)| (!instance.nested.children.is_empty()).then_some(*id))
            else {
                break;
            };
            cursor = id;
            let Some(mut instance) = self.instances.remove(&id) else {
                continue;
            };
            self.refresh_nested(id, &mut instance);
            self.store_updated(id, instance);
        }
        audio.reconcile_voices();
    }

    pub(super) fn finish_instance(&mut self, id: AudioEventId, instance: &mut EventInstance) {
        {
            let mut concurrency = self.concurrency.lock();
            concurrency.members.remove(&AudioConcurrencyPlayback::Event(id));
            concurrency.forced_stops.remove(&AudioConcurrencyPlayback::Event(id));
        }
        instance.state = EventState::Stopped;
        if let Some(observation) = instance
            .last_transition
            .as_mut()
            .filter(|observation| observation.progress.is_none())
        {
            observation.status.start_sample = instance
                .transition
                .as_ref()
                .and_then(|request| request.at.as_ref())
                .map(acacia_audio_clock::AudioScheduledTime::deadline_sample);
            if observation.status.phase == acacia_audio_mixer::event::transition_status::AudioTransitionPhase::Preparing
            {
                observation.status.phase =
                    acacia_audio_mixer::event::transition_status::AudioTransitionPhase::Cancelled;
            }
        }
        instance.transition = None;
        instance.retiring.clear();
        instance.transition_matches.fill(false);
        instance.pending_clip = None;
        instance.pending_layers.clear();
        instance.layer_start = None;
        instance.start_at = None;
        instance.nested.pending = None;
        instance.snapshot.reset();
        instance.timeline_actions.clear();
        instance.seek = None;
        instance.programmer_clip = None;
        instance.music = Default::default();
        instance.bank_leases = Default::default();
        instance.reset_parameters();
        self.notices
            .push(PendingNotice::EventStopped(AudioEventStoppedNotice { event: id }));
    }

    pub(super) fn emit_markers(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        previous: f64,
        sample: u64,
        rate: f64,
    ) {
        if instance.paused()
            || instance
                .start_at
                .as_ref()
                .is_none_or(|start| start.deadline_sample() > sample)
        {
            return;
        }
        for (index, marker) in instance.definition.timeline.markers.iter().enumerate() {
            let position = f64::from(marker.position_seconds);
            if (position > previous || (position == previous && !instance.initial_markers_sent))
                && position <= instance.timeline
            {
                self.notices.push(PendingNotice::Marker(AudioMarkerNotice {
                    event: id,
                    index: index as u32,
                    dsp_sample: sample.saturating_sub(((instance.timeline - position) * rate).round() as u64),
                }));
            }
        }
        for (index, action) in instance.definition.timeline.actions.iter().enumerate() {
            let position = f64::from(action.position_seconds);
            if (position > previous || (position == previous && !instance.initial_markers_sent))
                && position <= instance.timeline
            {
                instance.timeline_actions.push(
                    index,
                    sample.saturating_sub(((instance.timeline - position) * rate).round() as u64),
                );
            }
        }
        instance.initial_markers_sent = true;
    }
}

pub(super) fn offset_placement(
    placement: Option<acacia_audio_mixer::state::options::AudioPlacement>,
    position: Option<glam::Vec3>,
    offset: glam::Vec3,
) -> Option<acacia_audio_mixer::state::options::AudioPlacement> {
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    let _ = (offset, position);
    placement.map(|placement| match placement {
        #[cfg(feature = "dimension-3d")]
        acacia_audio_mixer::state::options::AudioPlacement::At3D(position) => {
            acacia_audio_mixer::state::options::AudioPlacement::At3D((position.to_glam() + offset).to_script())
        }
        #[cfg(feature = "dimension-2d")]
        acacia_audio_mixer::state::options::AudioPlacement::At2D(position) => {
            acacia_audio_mixer::state::options::AudioPlacement::At2D(
                (position.to_glam() + glam::Vec2::new(offset.x, offset.z)).to_script(),
            )
        }
        #[cfg(feature = "dimension-3d")]
        acacia_audio_mixer::state::options::AudioPlacement::Attached3D(entity) => position.map_or(
            acacia_audio_mixer::state::options::AudioPlacement::Attached3D(entity),
            |position| acacia_audio_mixer::state::options::AudioPlacement::At3D((position + offset).to_script()),
        ),
        #[cfg(feature = "dimension-2d")]
        acacia_audio_mixer::state::options::AudioPlacement::Attached2D(entity) => position.map_or(
            acacia_audio_mixer::state::options::AudioPlacement::Attached2D(entity),
            |position| {
                acacia_audio_mixer::state::options::AudioPlacement::At2D(
                    (position.truncate() + glam::Vec2::new(offset.x, offset.z)).to_script(),
                )
            },
        ),
    })
}
