use super::queue::CapturedQueue;

use super::*;
use crate::RecordedSource;

use acacia_audio_mixer::mixer::state::{ActiveVoice, VoiceSampleSource};

use acacia_audio_core::VoiceId;
test_access! {

#[derive(Debug)]
enum Data {
    Pcm(Arc<[f32]>),
    Midi {
        current: acacia_audio_midi::MidiSampleBank,
        replacement: Option<acacia_audio_midi::MidiSampleBank>,
    },
    Graph {
        current: Arc<acacia_audio_source_graph::runtime::GraphAssets>,
        replacement: Option<Arc<acacia_audio_source_graph::runtime::GraphAssets>>,
    },
}
}

type Captured = (VoiceId, Data);
test_access! {

#[derive(Debug)]
pub(crate) struct Samples {
    captured: CapturedQueue<Captured>,
}
}

impl Samples {
    pub(super) fn new(
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        Ok(Self {
            captured: CapturedQueue::new(
                acacia_audio_mixer::mixer::voice_table::MAX_VIRTUAL_VOICES * 3,
                memory,
            )?,
        })
    }

    pub(super) fn bytes(mixer: &MixerEngine) -> Option<usize> {
        mixer.checkpoint_voices().try_fold(0usize, |bytes, voice| {
            let retained = if let VoiceSampleSource::Graph(graph) = &voice.sample_source {
                graph
                    .recording_renderers()
                    .try_fold(0usize, |bytes, renderer| {
                        bytes.checked_add(renderer.recording_assets().sample_bytes()?)
                    })?
            } else if let VoiceSampleSource::Midi(sampler) = &voice.sample_source {
                let current = sampler.capture_bank();
                let replacement =
                    midi_replacement(voice).filter(|bank| !current.shares_storage(bank));
                let bytes = current
                    .decoded_bytes()
                    .checked_add(replacement.map_or(0, |bank| bank.decoded_bytes()))?;
                usize::try_from(bytes).ok()?
            } else {
                Self::pcm(voice)
                    .map_or(0, |samples| samples.len())
                    .checked_mul(std::mem::size_of::<f32>())?
            };
            bytes.checked_add(retained)
        })
    }

    fn pcm(voice: &ActiveVoice) -> Option<&Arc<[f32]>> {
        match &voice.sample_source {
            VoiceSampleSource::Buffer(samples) => Some(samples),
            VoiceSampleSource::Granular(source) => Some(source.capture_data()),
            _ => None,
        }
    }
    test_access! {

        pub(crate) fn capture(&self, voice: &ActiveVoice) -> bool {
            let data = if let VoiceSampleSource::Graph(graph) = &voice.sample_source {
                Data::Graph {
                    current: Arc::clone(graph.recording_renderer().recording_assets()),
                    replacement: graph
                        .recording_replacement()
                        .map(|replacement| {
                            Arc::clone(replacement.recording_renderer().recording_assets())
                        }),
                }
            } else if let VoiceSampleSource::Midi(sampler) = &voice.sample_source {
                Data::Midi {
                    current: sampler.capture_bank().clone(),
                    replacement: midi_replacement(voice).cloned(),
                }
            } else if let Some(samples) = Self::pcm(voice) {
                Data::Pcm(Arc::clone(samples))
            } else {
                return true;
            };
            self.captured.push((voice.id, data))
        }
    }

    pub(super) fn restore(&self, state: &mut RecordedMixerState) -> bool {
        let mut samples = self.captured.snapshot().iter();
        for saved in state.voices_mut() {
            match &saved.playback.source {
                RecordedSource::Buffer { .. }
                | RecordedSource::Midi { .. }
                | RecordedSource::Granular { .. }
                | RecordedSource::Graph { .. } => {}
                _ => continue,
            }
            let Some((id, data)) = samples.next() else {
                return false;
            };
            if *id != saved.playback.voice_id {
                return false;
            }
            match (&mut saved.playback.source, data) {
                (
                    RecordedSource::Midi { sampler },
                    Data::Midi {
                        current,
                        replacement,
                    },
                ) => {
                    if !sampler.restore_pcm(current) {
                        return false;
                    }
                    match (&mut saved.transport.seek, replacement) {
                        (Some(crate::RecordedPendingSeek::Midi { sampler, .. }), Some(bank)) => {
                            if !sampler.restore_pcm(bank) {
                                return false;
                            }
                        }
                        (Some(crate::RecordedPendingSeek::Midi { .. }), None) | (_, Some(_)) => {
                            return false;
                        }
                        (_, None) => {}
                    }
                }
                (
                    RecordedSource::Buffer { samples, .. }
                    | RecordedSource::Granular { samples, .. },
                    Data::Pcm(data),
                ) if samples.is_empty() => *samples = data.to_vec(),
                (
                    RecordedSource::Graph { graph, replacement },
                    Data::Graph {
                        current,
                        replacement: assets,
                    },
                ) => {
                    if !restore_graph(graph, current) {
                        return false;
                    }
                    match (replacement, assets) {
                        (Some(replacement), Some(assets)) => {
                            if !restore_graph(&mut replacement.graph, assets) {
                                return false;
                            }
                        }
                        (None, None) => {}
                        _ => return false,
                    }
                }
                _ => return false,
            }
        }
        samples.next().is_none()
    }
}

fn midi_replacement(voice: &ActiveVoice) -> Option<&acacia_audio_midi::MidiSampleBank> {
    use acacia_audio_mixer::mixer::state::playhead::SeekTarget;
    match &voice.pending_seek.as_ref()?.target {
        SeekTarget::Midi(sampler) => Some(sampler.capture_bank()),
        _ => None,
    }
}

fn restore_graph(
    graph: &mut crate::RecordedGraph,
    assets: &acacia_audio_source_graph::runtime::GraphAssets,
) -> bool {
    use crate::{RecordedGraphAsset, RecordedGraphClipSource};
    use acacia_audio_core::AudioClipData;
    if graph.clips.len() != assets.clips_len() {
        return false;
    }
    for (name, clip) in &mut graph.clips {
        let Some(asset) = assets.clip(name) else {
            return false;
        };
        match (&mut clip.data, &asset.data) {
            (RecordedGraphAsset::Buffer { samples }, AudioClipData::Buffer(data))
                if samples.is_empty() =>
            {
                *samples = data.to_vec()
            }
            (RecordedGraphAsset::Streaming { .. }, AudioClipData::Streaming { .. }) => {}
            _ => return false,
        }
    }
    let mut copied = 0;
    for (id, source) in &mut graph.clip_nodes {
        if let RecordedGraphClipSource::Buffer { samples } = source {
            let Some(data) = assets.buffer(*id) else {
                return false;
            };
            if !samples.is_empty() {
                return false;
            }
            *samples = data.to_vec();
            copied += 1;
        }
    }
    copied == assets.buffers_len()
}
