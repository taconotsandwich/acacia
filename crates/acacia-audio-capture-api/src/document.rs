use crate::{
    AudioCommandApplication, AudioCommandCaptureStatus, AudioCommandDisposition,
    AudioRecordedRenderBlock,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub trait CaptureDocument: Sized {
    type AnalyzerObservation: Clone + std::fmt::Debug + Serialize + DeserializeOwned;
    type Checkpoint: Clone + std::fmt::Debug + Serialize + DeserializeOwned;
    type Command: Clone + std::fmt::Debug + Serialize + DeserializeOwned;
    type Config: Clone + std::fmt::Debug + Serialize + DeserializeOwned;
    type GraphInput: Clone + std::fmt::Debug + Serialize + DeserializeOwned;
    type StreamObservation: Clone + std::fmt::Debug + Serialize + DeserializeOwned;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioCommandRecord<D: CaptureDocument> {
    pub sequence: u64,
    pub submitted_dsp_sample: u64,
    pub command: D::Command,
    pub disposition: AudioCommandDisposition,
    pub application: Option<AudioCommandApplication>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioCommandCaptureLog<D: CaptureDocument> {
    pub checkpoint: Option<D::Checkpoint>,
    pub analyzer_observations: Vec<D::AnalyzerObservation>,
    pub stream_observations: Vec<D::StreamObservation>,
    pub sample_rate: u32,
    pub start_dsp_sample: u64,
    pub runtime_generation: u64,
    pub config: D::Config,
    pub status: AudioCommandCaptureStatus,
    pub commands: Vec<AudioCommandRecord<D>>,
    pub graph_inputs: Vec<D::GraphInput>,
    pub render_blocks: Vec<AudioRecordedRenderBlock>,
}
