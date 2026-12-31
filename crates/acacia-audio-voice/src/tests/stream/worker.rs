use super::*;
use acacia_audio_codec::stream::buffers::AudioStreamBufferOptions;
use acacia_audio_core::AudioMemory;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

/// Long enough for several idle waits to end in it.
const WINDOW: Duration = Duration::from_millis(500);
const PATIENCE: Duration = Duration::from_secs(20);

/// Counts the worker's rounds: every round drains the reclaims once.
#[derive(Debug)]
struct Rounds(Arc<AtomicUsize>);

impl ReclaimDrainer for Rounds {
    fn drain(&self) -> usize {
        self.0.fetch_add(1, Ordering::Relaxed);
        0
    }
}

fn driver() -> (Arc<StreamDriver>, Arc<AtomicUsize>) {
    let rounds = Arc::new(AtomicUsize::new(0));
    let driver = StreamDriver::new(
        1,
        AudioDiagnostics::default(),
        Rounds(Arc::clone(&rounds)),
        Arc::new(DspClock::new(48_000)),
        RenderLimits::new(256, 2),
        &AudioMemory::default(),
    )
    .unwrap();
    (driver, rounds)
}

fn clip(frames: usize) -> StreamOpen {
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
    StreamOpen {
        memory: AudioMemory::default(),
        source: StreamSource::Bytes(bytes.into_inner().into()),
        codec: AudioCodec::Wav,
        source_rate: 48_000,
        channels: 1,
        buffers: AudioStreamBufferOptions {
            ring_ms: 20,
            decode_frames: 1024,
            ..Default::default()
        },
        start_frame: 0,
        looping: false,
        loop_region: None,
        total_frames: frames as u64,
    }
}

fn wait_for(what: &str, reached: impl Fn() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !reached() {
        assert!(Instant::now() < deadline, "the worker did not {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The stream's permit comes back in the round that frees its slot.
fn wait_for_no_stream(driver: &StreamDriver) {
    wait_for("free its stream", || driver.count.load(Ordering::Acquire) == 0);
}

/// Holds the worker to the idle wait over a window. In the time the window
/// really took, the wait lets in one round each time it fits, and one that
/// was due as the window began.
fn assert_idle_pace(rounds: &AtomicUsize) {
    let began = Instant::now();
    let before = rounds.load(Ordering::Relaxed);
    std::thread::sleep(WINDOW);
    let ran = rounds.load(Ordering::Relaxed) - before;
    let most = (began.elapsed().as_nanos() / IDLE_WAIT.as_nanos()) as usize + 1;
    assert!(ran <= most, "{ran} rounds where the idle wait lets in {most}");
}

#[test]
fn a_worker_with_no_stream_open_goes_on_draining_reclaims_at_the_idle_wait() {
    let (driver, rounds) = driver();
    assert_eq!(driver.shared.wait_after_empty_round(), IDLE_WAIT);
    wait_for("go on with no stream open", || rounds.load(Ordering::Relaxed) >= 3);
    assert_idle_pace(&rounds);
}

#[test]
fn an_open_stream_holds_the_worker_to_the_refill_wait_until_its_reader_is_gone() {
    let (driver, rounds) = driver();
    let (reader, tail) = driver.open(clip(4_800)).unwrap();
    assert!(tail.is_none());
    wait_for("admit the stream", || {
        driver.shared.wait_after_empty_round() == REFILL_WAIT
    });
    // The reader takes nothing from the ring, so later rounds decode nothing
    // while the stream is still open.
    let later = rounds.load(Ordering::Relaxed) + 5;
    wait_for("look at the open stream again", || {
        rounds.load(Ordering::Relaxed) >= later
    });
    assert_eq!(driver.shared.wait_after_empty_round(), REFILL_WAIT);

    drop(reader);
    wait_for_no_stream(&driver);
    assert_eq!(driver.shared.wait_after_empty_round(), IDLE_WAIT);
    assert_idle_pace(&rounds);
}

#[test]
fn a_stream_opened_while_the_worker_idles_plays_every_frame() {
    let (driver, rounds) = driver();
    wait_for("go on with no stream open", || rounds.load(Ordering::Relaxed) >= 3);

    let (reader, _) = driver.open(clip(4_800)).unwrap();
    let mut source = reader.claim();
    let deadline = Instant::now() + PATIENCE;
    let mut heard = Vec::new();
    while heard.len() < 4_800 {
        assert!(Instant::now() < deadline, "the stream stopped at frame {}", heard.len());
        let mut block = [0.0; 256];
        let read = source.read_interleaved(&mut block, 256).frames_read;
        heard.extend_from_slice(&block[..read]);
        if read == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert_eq!(heard, (0..4_800).map(|frame| frame as f32).collect::<Vec<_>>());
}
