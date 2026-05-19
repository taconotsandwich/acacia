use crate::error::AudioError;

pub trait AudioDecoder: Send + 'static {
    /// Decode the next chunk of audio into the output buffer.
    /// Returns the number of frames decoded, or 0 at end-of-stream.
    fn decode(&mut self, output: &mut [f32], max_frames: usize) -> usize;

    /// Seek to a sample position.
    fn seek(&mut self, sample_position: u64) -> Result<u64, AudioError>;

    /// Total number of frames in the stream, if known.
    fn total_frames(&self) -> Option<u64>;

    /// Sample rate of the decoded audio.
    fn sample_rate(&self) -> u32;

    /// Number of channels.
    fn channels(&self) -> u16;
}
