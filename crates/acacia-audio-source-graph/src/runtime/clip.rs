use std::fmt::Debug;
use std::sync::Arc;

use acacia_audio_effects::AudioProcessorSnapshotError;

use acacia_audio_voice::voice::stream::StreamingVoiceSource;

pub enum GraphClipSource<'a> {
    Buffer(&'a Arc<[f32]>),
    Stream(&'a StreamingVoiceSource),
    Unsupported,
}

pub trait GraphClip: Debug + Send {
    fn restart(&mut self);
    fn stop(&mut self);
    /// Writes the next frame into `output`, one sample per channel of the
    /// clip, and returns whether the clip ended and the frames it lacked.
    fn sample(&mut self, dsp_sample: u64, rate: f32, output: &mut [f32]) -> (bool, u64);
    fn source(&self) -> GraphClipSource<'_>;
    fn visit_stream_mut(&mut self, visit: &mut dyn FnMut(&mut StreamingVoiceSource) -> bool) -> bool;
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError>;
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError>;
    fn load_snapshot(&mut self, bytes: &[u8]) -> Result<(), AudioProcessorSnapshotError>;
}
