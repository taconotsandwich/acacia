use acacia_audio_codec::stream::source::StreamSource;
use acacia_audio_core::AudioCodec;
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;
use acacia_audio_voice::stream::set::{StreamCounter, StreamPermit, StreamRequest, StreamSet};
use acacia_audio_voice::voice::stream::{
    StreamingReadStatus, StreamingVoiceConsumer, streaming_voice_with_latency,
};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::{Arc, atomic::Ordering};

#[path = "set/buffers.rs"]
mod buffers;
#[path = "set/loops.rs"]
mod loops;
#[path = "set/playhead.rs"]
mod playhead;

fn source(frames: usize, rate: u32) -> StreamSource {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::new(&mut bytes, spec).unwrap();
    for frame in 0..frames {
        writer.write_sample(frame as f32 / frames as f32).unwrap();
    }
    writer.finalize().unwrap();
    StreamSource::Bytes(bytes.into_inner().into())
}
