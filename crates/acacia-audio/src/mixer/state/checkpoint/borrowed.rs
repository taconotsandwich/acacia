use super::*;
use serde::{Serializer, ser::SerializeSeq};

pub(super) struct BorrowedMixerState<'a>(&'a MixerEngine);

impl<'a> BorrowedMixerState<'a> {
    pub(super) fn capture(
        mixer: &'a MixerEngine,
        samples: &crate::command_capture::checkpoint::Samples,
    ) -> Option<Self> {
        if mixer
            .graph
            .buses
            .iter()
            .any(|bus| bus.analyzers.iter().any(Option::is_some))
        {
            return None;
        }
        BorrowedBusGraph::capture(&mixer.graph)?;
        for voice in mixer.checkpoint_voices() {
            if voice.pcm.iter().any(Option::is_some) {
                return None;
            }
            BorrowedPreparedVoice::capture(voice)?;
            if !samples.capture(voice) {
                return None;
            }
        }
        for spatial in &mixer.spatial_voices {
            if spatial.voice.is_some() {
                spatial.recorded(mixer.output_sample_rate)?;
            }
        }
        Some(Self(mixer))
    }
}

impl Serialize for BorrowedMixerState<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mixer = self.0;
        RecordedMixerState {
            position: mixer
                .command_position
                .current(mixer.clock.current_samples()),
            graph: BorrowedBusGraph::capture(&mixer.graph).expect("validated graph"),
            active: Voices(mixer, false),
            scheduled: Voices(mixer, true),
            spatial: Spatial(mixer),
            reverb: RecordedReverbZones {
                zones: mixer.reverb_zones.zones.as_slice(),
                buses: mixer.reverb_zones.buses,
                fades: mixer.reverb_zones.fades,
            },
            // Binary history precedes this JSON in the checkpoint buffer and
            // is filled into the exported recording on the control thread.
            compensation: mixer.compensation.as_ref().map(|_| &[] as &[u8]),
            groups: &[] as &[crate::RecordedGroupCheckpoint],
            transitions: Transitions(mixer),
            limits: mixer.render_limits,
            layout: mixer.mix_layout.as_ref(),
            sample_rate: mixer.output_sample_rate,
            spatializer: mixer.spatializer,
            master_id: mixer.master_id,
            master_volume: mixer.master_volume,
            listeners: mixer.listeners,
            speed_of_sound: mixer.speed_of_sound,
            default_speed_of_sound: mixer.default_speed_of_sound,
            paused: mixer.clock.is_paused(),
        }
        .serialize(serializer)
    }
}

struct Transitions<'a>(&'a MixerEngine);
impl Serialize for Transitions<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.transitions.len()))?;
        for group in self.0.transitions.iter() {
            sequence.serialize_element(
                &group
                    .as_deref()
                    .map(crate::command_capture::transition::checkpoint::Pending),
            )?;
        }
        sequence.end()
    }
}

struct Voices<'a>(&'a MixerEngine, bool);
impl Serialize for Voices<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(if self.1 {
            self.0.scheduled_voices.slots().len()
        } else {
            self.0.active_voices.slots().len()
        }))?;
        let mut voice = |value: Option<&ActiveVoice>| {
            sequence.serialize_element(
                &value
                    .map(|voice| {
                        Ok::<_, S::Error>(RecordedMixerVoice {
                            physical_slot: voice.physical_slot,
                            group_start: voice.group_start.as_ref().map(|gate| gate.id),
                            voice: BorrowedPreparedVoice::capture(voice)
                                .ok_or_else(|| {
                                    serde::ser::Error::custom("voice state cannot be captured")
                                })?
                                .without_pcm(),
                        })
                    })
                    .transpose()?,
            )
        };
        if self.1 {
            for value in self.0.scheduled_voices.slots() {
                voice(value.as_ref().map(|value| &value.voice))?;
            }
        } else {
            for value in self.0.active_voices.slots() {
                voice(value.as_ref())?;
            }
        }
        sequence.end()
    }
}

struct Spatial<'a>(&'a MixerEngine);
impl Serialize for Spatial<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.spatial_voices.len()))?;
        for value in &self.0.spatial_voices {
            sequence.serialize_element(&value.recorded(self.0.output_sample_rate))?;
        }
        sequence.end()
    }
}
