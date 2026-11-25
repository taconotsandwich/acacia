use std::fmt::Debug;
use std::sync::Arc;

use acacia_audio_effects::DspSnapshotError;

use acacia_audio_voice::voice::stream::StreamingVoiceSource;

test_access! {
pub(crate) enum GraphClipSource<'a> {
    Buffer(&'a Arc<[f32]>),
    Stream(&'a StreamingVoiceSource),
    Unsupported,
}
}

test_access! {
pub(crate) trait GraphClip: Debug + Send {
    fn restart(&mut self);
    fn stop(&mut self);
    fn sample(
        &mut self,
        dsp_sample: u64,
        rate: f32,
    ) -> ([f32; acacia_audio_core::MAX_AUDIO_CHANNELS], bool, u64);
    fn source(&self) -> GraphClipSource<'_>;
    fn visit_stream_mut(
        &mut self,
        visit: &mut dyn FnMut(&mut StreamingVoiceSource) -> bool,
    ) -> bool;
    fn snapshot_size(&self) -> Result<usize, DspSnapshotError>;
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, DspSnapshotError>;
    fn load_snapshot(&mut self, bytes: &[u8]) -> Result<(), DspSnapshotError>;
}
}
