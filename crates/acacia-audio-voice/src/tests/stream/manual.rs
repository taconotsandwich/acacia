use super::*;
use crate::stream::diagnostics::AudioDiagnostics;
use crate::stream::reclaim::ReclaimDrainer;
use crate::stream::worker::{StreamDriver, StreamOpen};
use acacia_audio_codec::stream::buffers::AudioStreamBufferOptions;
use acacia_audio_codec::stream::source::StreamSource;
use acacia_audio_core::{AudioCodec, AudioMemory, RenderLimits};

#[derive(Debug)]
struct NothingToReclaim;

impl ReclaimDrainer for NothingToReclaim {
    fn drain(&self) -> usize {
        0
    }
}

fn counting_wav(frames: usize) -> StreamSource {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::new(&mut bytes, spec).unwrap();
    for frame in 0..frames {
        writer.write_sample(frame as f32).unwrap();
    }
    writer.finalize().unwrap();
    StreamSource::Bytes(bytes.into_inner().into())
}

// The worker thread refills only to 1% of the 960-frame ring, so a full ring
// can only come from the reading thread decoding under the manual clock.
#[test]
fn a_manual_clock_read_decodes_on_the_reading_thread_until_the_block_is_buffered() {
    let clock = Arc::new(DspClock::new(48_000));
    clock.set_manual_output(true);
    let driver = StreamDriver::new(
        1,
        AudioDiagnostics::default(),
        NothingToReclaim,
        clock,
        RenderLimits::new(256, 2),
        &AudioMemory::default(),
    )
    .unwrap();
    let (consumer, _) = driver
        .open(StreamOpen {
            memory: AudioMemory::default(),
            source: counting_wav(4_800),
            codec: AudioCodec::Wav,
            source_rate: 48_000,
            channels: 1,
            buffers: AudioStreamBufferOptions {
                ring_ms: 20,
                decode_frames: 1024,
                refill_percent: 1,
                prebuffer_percent: 1,
                ..Default::default()
            },
            start_frame: 0,
            looping: false,
            loop_region: None,
            total_frames: 4_800,
        })
        .unwrap();
    let mut source = consumer.claim();
    let mut output = vec![0.0; 960];
    assert_eq!(source.read_interleaved(&mut output, 960).frames_read, 960);
    assert_eq!(output, (0..960).map(|frame| frame as f32).collect::<Vec<_>>());
}
