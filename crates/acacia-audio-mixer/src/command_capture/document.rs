use super::*;
use acacia_audio_core::SpeakerLayout;
use acacia_audio_spatial::reverb_zone::RecordedReverbZones;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioCommandRecord<GraphDefinition = crate::SourceGraphDefinition> {
    pub sequence: u64,
    pub submitted_dsp_sample: u64,
    pub command: RecordedAudioCommand<GraphDefinition>,
    pub disposition: AudioCommandDisposition,
    pub application: Option<AudioCommandApplication>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioCommandCaptureLog<GraphDefinition = crate::SourceGraphDefinition> {
    pub checkpoint: Option<Checkpoint<GraphDefinition>>,
    pub analyzer_observations: Vec<RecordedAnalyzerObservation>,
    pub stream_observations: Vec<RecordedStreamObservation>,
    pub sample_rate: u32,
    pub start_dsp_sample: u64,
    pub runtime_generation: u64,
    pub config: crate::AudioConfig,
    pub status: AudioCommandCaptureStatus,
    pub commands: Vec<AudioCommandRecord<GraphDefinition>>,
    pub graph_inputs: Vec<RecordedGraphInput>,
    pub render_blocks: Vec<AudioRecordedRenderBlock>,
}

type CheckpointVoice<GraphDefinition> = RecordedPreparedVoice<RecordedPlayback<GraphDefinition>>;
pub(crate) type Checkpoint<GraphDefinition> = RecordedMixerState<
    RecordedBusGraph,
    Vec<Option<RecordedMixerVoice<CheckpointVoice<GraphDefinition>>>>,
    Vec<Option<RecordedSpatialVoice>>,
    RecordedReverbZones,
    SpeakerLayout,
    Vec<u8>,
    Vec<crate::RecordedGroupCheckpoint>,
    Vec<Option<crate::RecordedTransition<Vec<CheckpointVoice<GraphDefinition>>>>>,
>;
