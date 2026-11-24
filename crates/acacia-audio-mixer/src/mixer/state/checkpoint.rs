use super::*;
use crate::command_capture::{
    graph_replay::ReplayContext, transition_voice::BorrowedPreparedVoice,
};
use crate::mixer::graph::recorded::BorrowedBusGraph;

use crate::spatial::voice::RecordedSpatialVoice;
use crate::spatial::voice::SpatialVoiceState;
use acacia_audio_spatial::spatial::hrtf::Spatializer;

use crate::RecordedBusGraph;
use crate::RecordedPreparedVoice;
use acacia_audio_capture_api::AudioCommandApplication;
use acacia_audio_core::{AudioError, SpeakerLayout};
use acacia_audio_spatial::reverb_zone::RecordedReverbZones;
use serde::{Deserialize, Serialize};

#[cfg(feature = "test-support")]
pub mod analyzers;
#[cfg(not(feature = "test-support"))]
mod analyzers;
#[cfg(feature = "test-support")]
pub mod borrowed;
#[cfg(not(feature = "test-support"))]
mod borrowed;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedMixerVoice<P = RecordedPreparedVoice> {
    pub voice: P,
    pub physical_slot: Option<usize>,
    pub group_start: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedMixerState<
    G = RecordedBusGraph,
    V = Vec<Option<RecordedMixerVoice>>,
    S = Vec<Option<RecordedSpatialVoice>>,
    R = RecordedReverbZones,
    L = SpeakerLayout,
    C = Vec<u8>,
    Q = Vec<crate::RecordedGroupCheckpoint>,
    T = Vec<Option<crate::RecordedTransition>>,
    X = Option<RecordedReflections>,
> {
    pub position: AudioCommandApplication,
    pub graph: G,
    pub active: V,
    pub scheduled: V,
    pub spatial: S,
    pub reverb: R,
    pub compensation: Option<C>,
    pub groups: Q,
    pub transitions: T,
    pub reflections: X,
    pub limits: RenderLimits,
    pub layout: L,
    pub sample_rate: u32,
    pub spatializer: Spatializer,
    pub master_id: BusId,
    pub master_volume: f32,
    pub listeners: ListenerSet,
    pub speed_of_sound: f32,
    pub default_speed_of_sound: f32,
    pub paused: bool,
}

impl<D> crate::command_capture::MixerCheckpoint<D> {
    pub(crate) fn voices(
        &self,
    ) -> impl Iterator<Item = &RecordedPreparedVoice<crate::RecordedPlayback<D>>> {
        self.active
            .iter()
            .chain(&self.scheduled)
            .flatten()
            .map(|voice| &voice.voice)
            .chain(
                self.transitions
                    .iter()
                    .flatten()
                    .flat_map(|transition| &transition.voices),
            )
    }

    pub(crate) fn voices_mut(
        &mut self,
    ) -> impl Iterator<Item = &mut RecordedPreparedVoice<crate::RecordedPlayback<D>>> {
        self.active
            .iter_mut()
            .chain(&mut self.scheduled)
            .flatten()
            .map(|voice| &mut voice.voice)
            .chain(
                self.transitions
                    .iter_mut()
                    .flatten()
                    .flat_map(|transition| &mut transition.voices),
            )
    }
}

impl MixerEngine {
    pub(crate) fn checkpoint_voices(&self) -> impl Iterator<Item = &ActiveVoice> {
        self.active_voices
            .slots()
            .iter()
            .flatten()
            .chain(
                self.scheduled_voices
                    .slots()
                    .iter()
                    .flatten()
                    .map(|entry| &entry.voice),
            )
            .chain(
                self.transitions
                    .iter()
                    .flatten()
                    .flat_map(|group| group.voices.iter().flatten()),
            )
    }

    pub(crate) fn checkpoint_voices_mut(&mut self) -> impl Iterator<Item = &mut ActiveVoice> {
        self.active_voices
            .slots_mut()
            .iter_mut()
            .flatten()
            .chain(
                self.scheduled_voices
                    .slots_mut()
                    .iter_mut()
                    .flatten()
                    .map(|entry| &mut entry.voice),
            )
            .chain(
                self.transitions
                    .iter_mut()
                    .flatten()
                    .flat_map(|group| group.voices.iter_mut().flatten()),
            )
    }
    test_access! {

        pub(crate) fn checkpoint_transitions(&self) -> &[Option<Box<crate::command::VoiceTransition>>] {
            &self.transitions
        }
    }

    pub(crate) fn checkpoint_compensation(
        &self,
    ) -> Option<&crate::mixer::compensation::LatencyCompensation> {
        self.compensation.as_deref()
    }

    pub(crate) fn write_checkpoint(
        &self,
        output: &mut dyn std::io::Write,
        samples: &crate::command_capture::checkpoint::Samples,
    ) -> bool {
        let Some(state) = borrowed::BorrowedMixerState::capture(self, samples) else {
            return false;
        };
        serde_json::to_writer(output, &state).is_ok()
    }

    pub(crate) fn restore_checkpoint(
        &mut self,
        state: RecordedMixerState,
        context: &mut ReplayContext,
    ) -> Result<(), AudioError> {
        if state.limits != self.render_limits
            || state.sample_rate != self.output_sample_rate
            || state.layout != **self.mix_layout
            || state.spatializer != self.spatializer
            || state.active.len() != self.active_voices.slots().len()
            || state.scheduled.len() != self.scheduled_voices.slots().len()
            || state.spatial.len() != self.spatial_voices.len()
            || state.transitions.len() != self.transitions.len()
            || state.graph.limits != state.limits
            || state.graph.config.sample_rate != state.sample_rate
            || !state.master_volume.is_finite()
            || state.master_volume < 0.0
            || !state.speed_of_sound.is_finite()
            || state.speed_of_sound <= 0.0
            || !state.default_speed_of_sound.is_finite()
            || state.default_speed_of_sound <= 0.0
        {
            return Err(invalid());
        }
        // Keep both old slot arrays charged until the complete checkpoint is ready.
        let active_storage = self.active_voices.reserve_restore()?;
        let scheduled_storage = self.scheduled_voices.reserve_restore()?;
        let mut ids = std::collections::HashSet::new();
        for (scheduled, voices) in [(false, &state.active), (true, &state.scheduled)] {
            for saved in voices.iter().flatten() {
                let id = saved.voice.playback.voice_id;
                if !ids.insert(id)
                    || (scheduled && saved.physical_slot.is_some())
                    || saved.physical_slot.is_some_and(|slot| {
                        state
                            .spatial
                            .get(slot)
                            .and_then(Option::as_ref)
                            .is_none_or(|spatial| spatial.voice != id)
                    })
                {
                    return Err(invalid());
                }
                if saved
                    .voice
                    .playback
                    .start
                    .spatializer
                    .as_ref()
                    .is_some_and(|spatializer| spatializer.sample_rate != state.sample_rate)
                {
                    return Err(invalid());
                }
            }
        }
        let mut spatial_ids = std::collections::HashSet::new();
        for spatial in state.spatial.iter().flatten() {
            if !spatial_ids.insert(spatial.voice) {
                return Err(invalid());
            }
        }
        let groups = crate::command_capture::checkpoint::groups::prepare(
            &state.groups,
            state.position.render_frame,
            &state.transitions,
            Arc::clone(&context.decision_failure),
            self.render_scratch.memory(),
        )?;
        let mut used_groups = std::collections::BTreeSet::new();
        let graph = state
            .graph
            .prepare(&mut context.analyzers, &mut context.schedule)?;
        if !graph.buses.iter().any(|bus| bus.id == state.master_id) {
            return Err(invalid());
        }
        let zones = crate::RecordedMixerCommand::SetReverbZones {
            zones: state.reverb,
        }
        .prepare(&mut context.analyzers, &mut context.schedule)?;
        let crate::AudioCommand::SetReverbZones(reverb) = zones else {
            unreachable!("reverb preparation");
        };
        let mut restore =
            |saved: Option<RecordedMixerVoice>| -> Result<Option<ActiveVoice>, AudioError> {
                saved
                    .map(|saved| {
                        let mut voice =
                            saved
                                .voice
                                .prepare(&state.layout, state.sample_rate, context)?;
                        voice.physical_slot = saved.physical_slot;
                        if let Some(id) = saved.group_start {
                            let gate = groups.get(&id).ok_or_else(invalid)?;
                            used_groups.insert(id);
                            voice.group_start = Some(Arc::clone(gate));
                        }
                        Ok(voice)
                    })
                    .transpose()
            };
        let mut active = Vec::with_capacity(state.active.len());
        for saved in state.active {
            active.push(restore(saved)?);
        }
        let mut scheduled = Vec::with_capacity(state.scheduled.len());
        for saved in state.scheduled {
            scheduled.push(
                restore(saved)?.map(|voice| crate::mixer::voice_table::ScheduledVoice { voice }),
            );
        }
        let mut pending = 0;
        for transition in state.transitions.iter().flatten() {
            for voice in &transition.voices {
                if !ids.insert(voice.playback.voice_id) {
                    return Err(invalid());
                }
                pending += 1;
            }
        }
        if pending > active.len() {
            return Err(invalid());
        }
        let transitions = state
            .transitions
            .into_iter()
            .map(|transition| {
                transition
                    .map(|transition| {
                        transition.prepare_checkpoint(
                            &groups,
                            &mut used_groups,
                            &state.layout,
                            state.sample_rate,
                            context,
                        )
                    })
                    .transpose()
            })
            .collect::<Result<Box<[_]>, _>>()?;
        if used_groups.len() != groups.len() {
            return Err(invalid());
        }
        let count = state.spatial.len();
        let mut saved_spatial = state.spatial.into_iter();
        let memory = self.render_scratch.memory();
        let spatial =
            acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(count, memory, |_| {
                saved_spatial
                    .next()
                    .expect("validated spatial slots")
                    .map_or_else(
                        || SpatialVoiceState::new(state.spatializer, state.sample_rate, memory),
                        |saved| saved.prepare(state.spatializer, state.sample_rate, memory),
                    )
            })?;
        let compensation = state
            .compensation
            .map(|snapshot| {
                crate::mixer::compensation::LatencyCompensation::from_snapshot(&snapshot, memory)
            })
            .transpose()?;
        let reflections = state
            .reflections
            .map(|saved| saved.prepare(count, self.render_limits.max_frames, memory))
            .transpose()?;
        self.graph = graph;
        self.compensation = compensation;
        self.reverb_zones = reverb;
        self.active_voices.restore_slots(active, active_storage);
        self.scheduled_voices
            .restore_slots(scheduled, scheduled_storage);
        self.spatial_voices = spatial;
        self.reflections = reflections.map(Box::new);
        self.transitions = transitions;
        self.master_id = state.master_id;
        self.master_volume = state.master_volume;
        self.listeners = state.listeners;
        self.speed_of_sound = state.speed_of_sound;
        self.default_speed_of_sound = state.default_speed_of_sound;
        self.command_position.restore(state.position);
        self.clock.set_replay_sample(state.position.dsp_sample);
        self.clock.set_paused(state.paused);
        Ok(())
    }
}
test_access! {

fn invalid() -> AudioError {
    AudioError::InvalidParameter {
        name: "mixer checkpoint",
        reason: "invalid mixer format, voice slots, or routing state",
    }
}
}
