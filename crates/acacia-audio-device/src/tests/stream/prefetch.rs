use crate::AudioState;
#[cfg(test)]
use acacia_audio_clock::DspClock;
use acacia_audio_codec::StreamBufferOptionsInternal;
use acacia_audio_codec::stream::buffers::StreamBufferOptions;
#[cfg(feature = "wav")]
use acacia_audio_codec::stream::source::StreamSource;
#[cfg(feature = "wav")]
use acacia_audio_core::AudioCodec;
use acacia_audio_core::AudioError;
#[cfg(test)]
use acacia_audio_core::RenderLimits;
use acacia_audio_core::{AudioClip, AudioClipData, AudioMemory, AudioMemoryCategory};
use acacia_audio_mixer::mixer::reclaim::reclaim_channel;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{config::AudioConfig, state::options::PlayOptions};
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;
use acacia_audio_voice::stream::prefetch::AudioStreamPrefetchInternal;
use acacia_audio_voice::stream::prefetch::{AudioStreamPrefetch, fill};
#[cfg(feature = "wav")]
use acacia_audio_voice::stream::set::StreamRequest;
use acacia_audio_voice::stream::set::{StreamCounter, StreamPermit, StreamSet};
use acacia_audio_voice::stream::worker::StreamDriver;
use acacia_audio_voice::stream::worker::StreamOpen;
#[cfg(feature = "wav")]
use acacia_audio_voice::voice::stream::buffer::streaming_voice_with_capacity;
use acacia_audio_voice::voice::stream::{StreamingReadStatus, StreamingVoiceSource};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
#[cfg(feature = "wav")]
use crossbeam_channel::Receiver;
use std::sync::Arc;
use std::time::Duration;

const RATE: u32 = 1000;
/// A 256 frame ring at `RATE`, and a block of half that.
const BLOCK: usize = 128;

fn buffers() -> StreamBufferOptions {
    StreamBufferOptions {
        ring_ms: 256,
        decode_frames: 128,
        refill_percent: 100,
        prebuffer_percent: 50,
        ..Default::default()
    }
}

/// Never zero, so silence where a frame belongs shows.
fn sample(frame: usize, channel: usize) -> f32 {
    (frame + 1) as f32 / 65_536.0 * if channel == 0 { 1.0 } else { -1.0 }
}

fn write_wav(
    frames: usize,
    rate: u32,
    channels: u16,
    value: impl Fn(usize, usize) -> f32,
) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let spec = hound::WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::new(&mut bytes, spec).unwrap();
    for frame in 0..frames {
        for channel in 0..usize::from(channels) {
            writer.write_sample(value(frame, channel)).unwrap();
        }
    }
    writer.finalize().unwrap();
    bytes.into_inner()
}

fn wav(frames: usize, rate: u32, channels: u16) -> Vec<u8> {
    write_wav(frames, rate, channels, sample)
}

fn silent_wav(frames: usize, rate: u32, channels: u16) -> Vec<u8> {
    write_wav(frames, rate, channels, |_, _| 0.0)
}

fn streaming(frames: usize, rate: u32, channels: u16) -> AudioClip {
    AudioClip::streaming_encoded(
        "prefetch.wav".into(),
        AudioCodec::Wav,
        wav(frames, rate, channels).into(),
        rate,
        channels,
        frames as u64,
        frames as f64 / f64::from(rate),
    )
}

/// What a voice of `clip` asks the stream driver to open: its bytes, else its file.
fn stream_open(clip: &AudioClip, memory: &AudioMemory) -> StreamOpen {
    let AudioClipData::Streaming {
        path,
        encoded,
        codec,
    } = &clip.data
    else {
        unreachable!("streaming clip")
    };
    StreamOpen {
        memory: memory.clone(),
        source: encoded.as_ref().map_or_else(
            || StreamSource::Path(Arc::clone(path)),
            |bytes| StreamSource::Bytes(Arc::clone(bytes)),
        ),
        codec: *codec,
        source_rate: clip.sample_rate,
        channels: clip.channels,
        buffers: buffers(),
        start_frame: 0,
        looping: false,
        loop_region: None,
        total_frames: clip.frames,
    }
}

/// A stream set the test pumps itself, so the decoder runs only when and only as
/// far as the test says: a throttled source with no clock in it.
struct Throttled {
    set: StreamSet,
    count: Arc<StreamCounter>,
    diagnostics: AudioDiagnostics,
}

impl Throttled {
    fn new(memory: &AudioMemory) -> Self {
        let diagnostics = AudioDiagnostics::default();
        Self {
            set: StreamSet::new(1, diagnostics.clone(), memory).unwrap(),
            count: StreamCounter::new(memory).unwrap(),
            diagnostics,
        }
    }

    /// `StreamDriver::request` without the worker it wakes.
    fn open(&mut self, open: StreamOpen) -> StreamingVoiceSource {
        let ring = open.buffers.capacity_frames(open.source_rate).unwrap();
        let (mut producer, consumer) = streaming_voice_with_capacity(
            open.source_rate,
            open.channels,
            ring,
            ring,
            None,
            Some(&open.memory),
        )
        .unwrap();
        let start_frame = fill(&open, &mut producer);
        self.set.open(
            StreamRequest {
                restart: None,
                buffers: open.buffers,
                source: open.source,
                codec: open.codec,
                source_rate: open.source_rate,
                start_frame,
                looping: open.looping,
                loop_region: open.loop_region,
                release: None,
                producer,
                permit: StreamPermit::acquire(&self.count, 1).unwrap(),
            }
            .prepare()
            .unwrap(),
        );
        consumer.claim()
    }
}

/// Read one mono callback, without allocating, and check it is `expected` frames
/// of the clip from `position` and silence after.
fn read(
    stream: &mut StreamingVoiceSource,
    position: usize,
    requested: usize,
    expected: usize,
) -> StreamingReadStatus {
    let mut output = [f32::NAN; 64];
    let mut result = None;
    let operations = measure_memory_operations(|| {
        result = Some(stream.read_interleaved(&mut output[..requested], requested));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let result = result.unwrap();
    assert_eq!(result.frames_read, expected, "at frame {position}");
    assert!(!result.generation_changed);
    for (index, value) in output[..requested].iter().enumerate() {
        let wanted = if index < expected {
            sample(position + index, 0)
        } else {
            0.0
        };
        assert_eq!(*value, wanted, "at frame {}", position + index);
    }
    result.status
}

#[test]
fn a_prefetched_voice_plays_through_a_throttled_decoder_without_starving() {
    const FRAMES: usize = 1024;
    const CALLBACK: usize = 16;
    let memory = AudioMemory::default();
    let clip = streaming(FRAMES, RATE, 1);
    let prefetch = AudioStreamPrefetch::new(&clip, buffers(), &memory).unwrap();
    assert_eq!(prefetch.frames(), BLOCK as u64);
    let mut stage = Throttled::new(&memory);
    let mut stream = stage.open(stream_open(&clip, &memory));
    assert!(stream.is_primed());

    // The decoder does not run at all for the length of the block.
    let mut position = 0;
    while position < BLOCK {
        read(&mut stream, position, CALLBACK, CALLBACK);
        position += CALLBACK;
    }
    assert_eq!(stream.underrun_frames(), 0);

    // Then it delivers only what each callback consumes, and the first frame it
    // decodes follows the block's last.
    while position < FRAMES {
        assert_eq!(stage.set.pump(CALLBACK, false), CALLBACK);
        let status = read(&mut stream, position, CALLBACK, CALLBACK);
        position += CALLBACK;
        let wanted = if position == FRAMES {
            StreamingReadStatus::Ended
        } else {
            StreamingReadStatus::Running
        };
        assert_eq!(status, wanted);
    }
    assert_eq!(stream.underrun_frames(), 0);
    assert_eq!(stage.diagnostics.stream_buffers().decoded_frames, 896);
}

#[test]
fn the_same_stream_without_a_block_waits_for_that_decoder() {
    let memory = AudioMemory::default();
    let clip = streaming(1024, RATE, 1);
    let mut stage = Throttled::new(&memory);
    let mut stream = stage.open(stream_open(&clip, &memory));
    assert!(!stream.is_primed());
    read(&mut stream, 0, 16, 0);
    assert_eq!(stage.set.pump(16, false), 16);
    assert!(!stream.is_primed());
    read(&mut stream, 0, 16, 0);
}

#[test]
fn a_prefetched_voice_plays_its_block_with_the_worker_locked_out() {
    let (_, reclaims) = reclaim_channel(1, &AudioMemory::default()).unwrap();
    let memory = AudioMemory::default();
    let clip = streaming(1024, RATE, 1);
    let _prefetch = AudioStreamPrefetch::new(&clip, buffers(), &memory).unwrap();
    let driver = StreamDriver::new(
        1,
        AudioDiagnostics::default(),
        reclaims,
        Arc::new(DspClock::new(RATE)),
        RenderLimits::new(128, 1),
        &memory,
    )
    .unwrap();
    let (consumer, release) = driver.open(stream_open(&clip, &memory)).unwrap();
    assert!(release.is_none());
    let worker = driver.shared.state.lock().unwrap();
    let monitor = consumer.monitor();
    let mut stream = consumer.claim();

    assert!(stream.is_primed());
    let mut position = 0;
    while position < BLOCK {
        read(&mut stream, position, 16, 16);
        position += 16;
    }
    assert_eq!(stream.underrun_frames(), 0);
    drop(worker);

    // The worker takes over from the block's last frame.
    acacia_audio_io::workloads::wait::wait_until(
        "the worker stopped prefetching",
        Some(DECODER_PREFILL_PATIENCE),
        || {
            while position < 1024 {
                let ready = monitor.buffered_frames().min(16).min(1024 - position);
                if ready == 0 {
                    return None;
                }
                read(&mut stream, position, ready, ready);
                position += ready;
            }
            Some(())
        },
    );
}

struct Render {
    audio: AudioState,
    engine: MixerEngine,
    receiver: Receiver<acacia_audio_mixer::command::AudioCommand>,
}

impl Render {
    fn new() -> Self {
        let config = AudioConfig {
            sample_rate: 48_000,
            buffer_size: 256,
            stream_ring_ms: 100,
            stream_decode_frames: 128,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(16);
        let audio = AudioState::new(sender, &config);
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        Self {
            audio,
            engine,
            receiver,
        }
    }

    /// Start `clip` and render it. Everything here is what the audio thread does
    /// with the voice, and the whole of it stays inside one measurement.
    fn start(&mut self, clip: &AudioClip, callbacks: usize) -> Vec<f32> {
        self.audio.play(clip, &PlayOptions::default()).unwrap();
        let mut commands: Vec<_> = self.receiver.try_iter().collect();
        let mut output = vec![0.0; 256 * 2 * callbacks];
        let engine = &mut self.engine;
        let operations = measure_memory_operations(|| {
            for command in commands.drain(..) {
                engine.apply_command(command).unwrap();
            }
            for callback in output.as_chunks_mut::<512>().0 {
                engine.render(callback, 256, 2, 48_000);
                engine.advance_clock(256);
            }
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        output
    }
}

#[test]
fn a_prefetched_voice_starts_on_the_same_sample_as_a_buffered_one_without_allocating() {
    const FRAMES: usize = 48_000;
    const CALLBACKS: usize = 4;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), wav(FRAMES, 48_000, 2)).unwrap();
    let streamed = AudioClip::streaming(
        file.path().to_path_buf(),
        AudioCodec::Wav,
        48_000,
        2,
        FRAMES as u64,
        1.0,
    );
    let pcm: Arc<[f32]> = (0..FRAMES)
        .flat_map(|frame| [sample(frame, 0), sample(frame, 1)])
        .collect();
    let buffered = AudioClip::buffered(pcm, 48_000, 2, FRAMES as u64, 1.0);

    let mut render = Render::new();
    let prefetch = render.audio.prefetch_stream(&streamed).unwrap();
    // A 100 ms ring prebuffers a quarter of itself, past what these callbacks read.
    assert_eq!(prefetch.frames(), 1200);
    // Whatever the worker decodes from here on is silence, so a voice that sounds
    // on these callbacks can only be reading the block, whenever the worker runs.
    // The silence keeps the file's length and time, as a rewrite within the
    // clock's resolution would, so the block still stands for the file.
    let written = modified(file.path());
    std::fs::write(file.path(), silent_wav(FRAMES, 48_000, 2)).unwrap();
    set_modified(file.path(), written);
    let actual = render.start(&streamed, CALLBACKS);
    let expected = Render::new().start(&buffered, CALLBACKS);

    assert_ne!(expected[0], 0.0);
    assert_eq!(actual.len(), expected.len());
    let first = actual
        .iter()
        .zip(&expected)
        .position(|(a, b)| (a - b).abs() > 1e-6);
    assert_eq!(first, None, "first differing sample");
    let diagnostics = render.engine.diagnostics();
    assert_eq!(diagnostics.stream_underrun_frames, 0, "{diagnostics:?}");
    assert_eq!(diagnostics.stream_starvations, 0, "{diagnostics:?}");
}

fn modified(path: &std::path::Path) -> std::time::SystemTime {
    std::fs::metadata(path).unwrap().modified().unwrap()
}

fn set_modified(path: &std::path::Path, time: std::time::SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

/// What a stream opened for `open` starts with: the frame its decoder starts
/// from, and its first sample, which is silence when no block filled it.
fn served(open: StreamOpen) -> (u64, f32) {
    let ring = open.buffers.capacity_frames(open.source_rate).unwrap();
    let (mut producer, consumer) = streaming_voice_with_capacity(
        open.source_rate,
        open.channels,
        ring,
        ring,
        None,
        Some(&open.memory),
    )
    .unwrap();
    let start = fill(&open, &mut producer);
    let mut stream = consumer.claim();
    let mut first = [0.0; 1];
    stream.read_interleaved(&mut first, 1);
    (start, first[0])
}

#[test]
fn a_block_is_not_served_for_a_file_rewritten_under_its_clip() {
    const FRAMES: usize = 1024;
    let memory = AudioMemory::default();
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), wav(FRAMES, RATE, 1)).unwrap();
    let clip = AudioClip::streaming(
        file.path().to_path_buf(),
        AudioCodec::Wav,
        RATE,
        1,
        FRAMES as u64,
        FRAMES as f64 / f64::from(RATE),
    );
    let before = AudioStreamPrefetch::new(&clip, buffers(), &memory).unwrap();
    assert_eq!(
        served(stream_open(&clip, &memory)),
        (BLOCK as u64, sample(0, 0))
    );

    // The same length saved again a second later: the clip, its path and the old
    // block all live on, and the block holds what the file no longer does.
    let written = modified(file.path());
    std::fs::write(file.path(), silent_wav(FRAMES, RATE, 1)).unwrap();
    set_modified(file.path(), written + Duration::from_secs(1));
    assert_eq!(served(stream_open(&clip, &memory)), (0, 0.0));

    // A new handle decodes the file as it is now, beside the old block.
    let after = AudioStreamPrefetch::new(&clip, buffers(), &memory).unwrap();
    assert_eq!(served(stream_open(&clip, &memory)), (BLOCK as u64, 0.0));
    drop(before);
    assert_eq!(served(stream_open(&clip, &memory)), (BLOCK as u64, 0.0));
    drop(after);
    assert_eq!(served(stream_open(&clip, &memory)), (0, 0.0));
}

#[test]
fn a_loop_keeps_its_end_for_the_decoder_to_wrap_at() {
    let memory = AudioMemory::default();
    let clip = streaming(1024, RATE, 1);
    let _prefetch = AudioStreamPrefetch::new(&clip, buffers(), &memory).unwrap();
    let mut stage = Throttled::new(&memory);
    let mut open = stream_open(&clip, &memory);
    open.looping = true;
    open.loop_region = Some(8..64);
    let mut stream = stage.open(open);

    // 63 frames from the block, the 64th only from the decoder.
    read(&mut stream, 0, 63, 63);
    read(&mut stream, 63, 1, 0);
    assert_eq!(stage.set.pump(1, false), 1);
    read(&mut stream, 63, 1, 1);
    assert_eq!(stage.set.pump(16, false), 16);
    read(&mut stream, 8, 16, 16);
}

#[test]
fn a_clip_shorter_than_its_block_ends_through_the_decoder() {
    let memory = AudioMemory::default();
    let clip = streaming(32, RATE, 1);
    let prefetch = AudioStreamPrefetch::new(&clip, buffers(), &memory).unwrap();
    assert_eq!(prefetch.frames(), 31);
    let mut stage = Throttled::new(&memory);
    let mut stream = stage.open(stream_open(&clip, &memory));

    assert_eq!(read(&mut stream, 0, 31, 31), StreamingReadStatus::Running);
    assert_eq!(stage.set.pump(16, false), 1);
    assert_eq!(read(&mut stream, 31, 1, 1), StreamingReadStatus::Ended);
    assert_eq!(stream.underrun_frames(), 0);
}

#[test]
fn a_block_is_only_for_the_stream_it_was_decoded_from() {
    let memory = AudioMemory::default();
    let clip = streaming(1024, RATE, 1);
    let _prefetch = AudioStreamPrefetch::new(&clip, buffers(), &memory).unwrap();
    let start = |open: StreamOpen| {
        let ring = open.buffers.capacity_frames(open.source_rate).unwrap();
        let (mut producer, _consumer) = streaming_voice_with_capacity(
            open.source_rate,
            open.channels,
            ring,
            ring,
            None,
            Some(&open.memory),
        )
        .unwrap();
        (fill(&open, &mut producer), producer.buffered_frames())
    };

    assert_eq!(start(stream_open(&clip, &memory)), (BLOCK as u64, BLOCK));

    let mut seeking = stream_open(&clip, &memory);
    seeking.start_frame = 500;
    assert_eq!(start(seeking), (500, 0));

    // The same bytes in a new allocation are a reloaded clip.
    let reloaded = streaming(1024, RATE, 1);
    assert_eq!(start(stream_open(&reloaded, &memory)), (0, 0));

    let other_runtime = AudioMemory::default();
    assert_eq!(start(stream_open(&clip, &other_runtime)), (0, 0));
}

#[test]
fn a_block_is_shared_counted_and_released_with_its_last_handle() {
    let memory = AudioMemory::default();
    let clip = streaming(1024, RATE, 1);
    let before = memory.usage(None).reserved_bytes;

    let first = AudioStreamPrefetch::new(&clip, buffers(), &memory).unwrap();
    let held = memory.usage(None).reserved_bytes;
    assert!(held >= before + (BLOCK * size_of::<f32>()) as u64);
    let second = AudioStreamPrefetch::new(&clip, buffers(), &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, held);

    drop(first);
    assert_eq!(memory.usage(None).reserved_bytes, held);
    drop(second);
    assert_eq!(memory.usage(None).reserved_bytes, before);

    let ring = buffers().capacity_frames(RATE).unwrap();
    let open = stream_open(&clip, &memory);
    let (mut producer, _consumer) =
        streaming_voice_with_capacity(RATE, 1, ring, ring, None, Some(&memory)).unwrap();
    assert_eq!(fill(&open, &mut producer), 0);
}

#[test]
fn a_block_over_the_memory_budget_fails_and_holds_nothing() {
    let memory = AudioMemory::default();
    let clip = streaming(1024, RATE, 1);
    let before = memory.usage(None).reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Samples), 16)
        .unwrap();
    assert!(matches!(
        AudioStreamPrefetch::new(&clip, buffers(), &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, before);
}

#[test]
fn a_buffered_clip_has_no_block_to_prefetch() {
    let clip = AudioClip::buffered(vec![0.0; 64].into(), RATE, 1, 64, 0.064);
    assert!(matches!(
        AudioStreamPrefetch::new(&clip, buffers(), &AudioMemory::default()),
        Err(AudioError::InvalidParameter { name: "clip", .. })
    ));
}

const DECODER_PREFILL_PATIENCE: std::time::Duration = std::time::Duration::from_secs(30);
