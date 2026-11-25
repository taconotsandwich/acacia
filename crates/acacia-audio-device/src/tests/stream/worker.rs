#[cfg(feature = "wav")]
use acacia_audio_codec::stream::source::StreamSource;
#[cfg(feature = "wav")]
use acacia_audio_core::AudioCodec;
#[cfg(feature = "wav")]
use acacia_audio_core::AudioError;
use acacia_audio_effects::dsp::DspEffect;
use acacia_audio_io::runtime_control::AudioRuntimeControl;
use acacia_audio_mixer::mixer::reclaim::{Reclaim, reclaim_channel};
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;
#[cfg(feature = "wav")]
use acacia_audio_voice::stream::set::StreamPermit;
#[cfg(feature = "wav")]
use acacia_audio_voice::stream::set::StreamRequest;
#[cfg(feature = "wav")]
use acacia_audio_voice::stream::worker::StreamDriver;
#[cfg(feature = "wav")]
use acacia_audio_voice::stream::worker::StreamOpen;
use crossbeam_channel::Sender;
use std::sync::Arc;
#[cfg(feature = "wav")]
use std::sync::atomic::Ordering;

#[cfg(feature = "wav")]
use acacia_audio_codec::StreamBufferOptionsInternal;
use std::time::Duration;

#[derive(Debug)]
struct DropNotice(Sender<std::thread::ThreadId>);

impl Drop for DropNotice {
    fn drop(&mut self) {
        self.0.send(std::thread::current().id()).unwrap();
    }
}

impl DspEffect for DropNotice {
    fn process(
        &mut self,
        _: &mut [f32],
        _: usize,
        _: usize,
        _: u32,
        _sidechain: Option<acacia_audio_effects::dsp::DspSidechain<'_>>,
    ) {
    }
    fn reset(&mut self) {}
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(&mut self, _: usize, _: acacia_audio_effects::dsp::DspValue<'_>) -> bool {
        false
    }
    fn param(&self, _: usize) -> Option<acacia_audio_effects::dsp::DspValue<'_>> {
        None
    }
    fn params(&self) -> &'static [acacia_audio_effects::dsp::DspParam] {
        &[]
    }
    fn name(&self) -> &'static str {
        "drop notice"
    }
    fn kind(&self) -> acacia_audio_effects::dsp::DspEffectKind {
        acacia_audio_effects::dsp::DspEffectKind::Gain
    }
}

#[test]
fn runtime_reuses_worker_and_reclaims_between_play_generations() {
    let control = AudioRuntimeControl::new(Default::default());
    let (mut reclaim_tx, reclaim_rx) = reclaim_channel(2, &control.memory).unwrap();
    let (notice_tx, notice_rx) = crossbeam_channel::bounded(4);
    let diagnostics = AudioDiagnostics::default();
    let driver = control
        .stream_driver(
            2,
            diagnostics.clone(),
            reclaim_rx.clone(),
            Arc::new(acacia_audio_clock::DspClock::new(48_000)),
            acacia_audio_core::RenderLimits::new(512, 2),
        )
        .unwrap();
    let first_generation = control.begin_generation();
    reclaim_tx
        .push(Reclaim::Effect(
            acacia_audio_mixer::dsp::chain::PreparedEffect::new(
                Box::new(DropNotice(notice_tx.clone())),
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
        ))
        .unwrap();
    let worker_thread = notice_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_ne!(worker_thread, std::thread::current().id());
    let weak = Arc::downgrade(&driver);
    drop(driver);
    control.retire(first_generation);

    reclaim_tx
        .push(Reclaim::Effect(
            acacia_audio_mixer::dsp::chain::PreparedEffect::new(
                Box::new(DropNotice(notice_tx.clone())),
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
        ))
        .unwrap();
    assert_eq!(
        notice_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        worker_thread
    );
    assert!(weak.upgrade().is_some());
    let second_generation = control.begin_generation();
    assert_ne!(first_generation, second_generation);
    let next = control
        .stream_driver(
            2,
            diagnostics,
            reclaim_rx,
            Arc::new(acacia_audio_clock::DspClock::new(48_000)),
            acacia_audio_core::RenderLimits::new(512, 2),
        )
        .unwrap();
    assert!(Arc::ptr_eq(&weak.upgrade().unwrap(), &next));
    reclaim_tx
        .push(Reclaim::Effect(
            acacia_audio_mixer::dsp::chain::PreparedEffect::new(
                Box::new(DropNotice(notice_tx)),
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
        ))
        .unwrap();
    assert_eq!(
        notice_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        worker_thread
    );
    drop(next);
    drop(control);
    assert!(weak.upgrade().is_none());
}

#[cfg(feature = "wav")]
pub(super) fn wav_source() -> StreamSource {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(
        &mut bytes,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for _ in 0..128 {
        writer.write_sample(0.25_f32).unwrap();
    }
    writer.finalize().unwrap();
    StreamSource::Bytes(bytes.into_inner().into())
}

#[cfg(feature = "wav")]
pub(super) fn wav_open(source: StreamSource, looping: bool) -> StreamOpen {
    StreamOpen {
        memory: acacia_audio_core::AudioMemory::default(),
        source,
        codec: AudioCodec::Wav,
        source_rate: 48_000,
        channels: 1,
        buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions {
            ring_ms: 20,
            decode_frames: 1024,
            ..Default::default()
        },
        start_frame: 0,
        looping,
        loop_region: None,
        total_frames: 128,
    }
}

#[test]
#[cfg(feature = "wav")]
fn shutdown_joins_worker_even_when_a_looping_consumer_is_retained() {
    let (_reclaim_tx, reclaim_rx) =
        reclaim_channel(1, &acacia_audio_core::AudioMemory::default()).unwrap();
    let driver = StreamDriver::new(
        1,
        AudioDiagnostics::default(),
        reclaim_rx,
        Arc::new(acacia_audio_clock::DspClock::new(48_000)),
        acacia_audio_core::RenderLimits::new(512, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let source = wav_source();
    let (consumer, _) = driver.open(wav_open(source.clone(), true)).unwrap();
    let (done, finished) = crossbeam_channel::bounded(1);
    std::thread::spawn(move || {
        driver.shutdown();
        assert_eq!(driver.count.load(Ordering::Acquire), 0);
        assert!(driver.open(wav_open(source, false)).is_err());
        driver.shutdown();
        done.send(()).unwrap();
    });
    finished
        .recv_timeout(Duration::from_secs(5))
        .expect("shutdown must not wait for the retained consumer");
    drop(consumer);
}

#[test]
#[cfg(feature = "wav")]
fn a_replacement_may_take_one_extra_slot_per_voice() {
    let (_reclaim_tx, reclaim_rx) =
        reclaim_channel(1, &acacia_audio_core::AudioMemory::default()).unwrap();
    let driver = StreamDriver::new(
        1,
        AudioDiagnostics::default(),
        reclaim_rx,
        Arc::new(acacia_audio_clock::DspClock::new(48_000)),
        acacia_audio_core::RenderLimits::new(512, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let source = wav_source();
    let first = driver.open(wav_open(source.clone(), false)).unwrap();
    assert!(matches!(
        driver.open(wav_open(source.clone(), false)),
        Err(AudioError::NoVoiceSlot)
    ));
    let replacement = driver.reopen(wav_open(source.clone(), false)).unwrap();
    assert!(matches!(
        driver.reopen(wav_open(source, false)),
        Err(AudioError::NoVoiceSlot)
    ));
    drop(replacement);
    drop(first);
}

#[test]
#[cfg(feature = "wav")]
fn shutdown_rejects_a_request_that_finished_preparing_after_the_worker_stopped() {
    let (_reclaim_tx, reclaim_rx) =
        reclaim_channel(1, &acacia_audio_core::AudioMemory::default()).unwrap();
    let driver = StreamDriver::new(
        1,
        AudioDiagnostics::default(),
        reclaim_rx,
        Arc::new(acacia_audio_clock::DspClock::new(48_000)),
        acacia_audio_core::RenderLimits::new(256, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let (producer, consumer) =
        acacia_audio_voice::voice::stream::streaming_voice_with_latency(48_000, 1, 1).unwrap();
    let request = StreamRequest {
        restart: None,
        buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions {
            decode_frames: 128,
            ..Default::default()
        },
        source: wav_source(),
        codec: AudioCodec::Wav,
        source_rate: 48_000,
        start_frame: 0,
        looping: false,
        loop_region: None,
        release: None,
        producer,
        permit: StreamPermit::acquire(&driver.count, 1).unwrap(),
    };
    driver.shutdown();
    assert!(matches!(
        driver.enqueue(request),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(driver.count.load(Ordering::Acquire), 0);
    assert!(driver.shared.state.lock().unwrap().receiver.is_empty());
    drop(consumer);
}

#[cfg(feature = "wav")]
#[test]
fn release_tail_admission_rolls_back_both_storage_and_stream_permit() {
    let (_reclaim_tx, reclaim_rx) =
        reclaim_channel(1, &acacia_audio_core::AudioMemory::default()).unwrap();
    let driver = StreamDriver::new(
        1,
        AudioDiagnostics::default(),
        reclaim_rx,
        Arc::new(acacia_audio_clock::DspClock::new(48_000)),
        acacia_audio_core::RenderLimits::new(256, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let memory = acacia_audio_core::AudioMemory::default();
    let mut request = wav_open(wav_source(), true);
    request.memory = memory.clone();
    request.loop_region = Some(0..64);
    let ring_frames = request
        .buffers
        .capacity_frames(request.source_rate)
        .unwrap();
    let bytes = (ring_frames + driver.decoded_frames.max(ring_frames)) as u64 * 4;
    let prepared = acacia_audio_codec::stream::decoder::storage::PreparedDecoder::new(
        AudioCodec::Wav,
        wav_source(),
        None,
        Some(&memory),
    )
    .unwrap();
    let decoder = memory.usage(None).reserved_bytes;
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes).unwrap();
    assert!(matches!(
        driver.open(request),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(driver.count.load(Ordering::Acquire), 0);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert!(driver.shared.state.lock().unwrap().receiver.is_empty());
    memory
        .set_limit(None, bytes * 2 + 2 * decoder + 1024 * 4)
        .unwrap();
    let mut request = wav_open(wav_source(), true);
    request.memory = memory.clone();
    request.loop_region = Some(0..64);
    assert!(matches!(
        driver.open(request),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(driver.count.load(Ordering::Acquire), 0);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert!(driver.shared.state.lock().unwrap().receiver.is_empty());
    memory
        .set_limit(None, bytes * 2 + 2 * decoder + 2 * 1024 * 4)
        .unwrap();
    let mut request = wav_open(wav_source(), true);
    request.memory = memory.clone();
    request.loop_region = Some(0..64);
    let consumers = driver.open(request).unwrap();
    driver.shutdown();
    assert_eq!(driver.count.load(Ordering::Acquire), 0);
    assert_eq!(memory.usage(None).reserved_bytes, bytes * 2);
    drop(consumers);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[cfg(feature = "wav")]
#[test]
fn release_decoder_capacity_is_admitted_before_queueing_the_body() {
    let (_reclaim_tx, reclaim_rx) =
        reclaim_channel(1, &acacia_audio_core::AudioMemory::default()).unwrap();
    let driver = StreamDriver::new(
        1,
        AudioDiagnostics::default(),
        reclaim_rx,
        Arc::new(acacia_audio_clock::DspClock::new(48_000)),
        acacia_audio_core::RenderLimits::new(256, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let file = tempfile::NamedTempFile::new().unwrap();
    let StreamSource::Bytes(bytes) = wav_source() else {
        unreachable!()
    };
    std::fs::write(file.path(), bytes).unwrap();
    let memory = acacia_audio_core::AudioMemory::default();
    let request = || {
        let mut request = wav_open(StreamSource::Path(file.path().into()), true);
        request.memory = memory.clone();
        request.loop_region = Some(0..64);
        request
    };
    let ring_frames = request().buffers.capacity_frames(48_000).unwrap();
    let rings = 2 * (ring_frames + driver.decoded_frames.max(ring_frames)) as u64 * 4;
    let prepared = acacia_audio_codec::stream::decoder::storage::PreparedDecoder::new(
        AudioCodec::Wav,
        request().source,
        Some((48_000, 1)),
        Some(&memory),
    )
    .unwrap();
    let reader = memory
        .usage(Some(acacia_audio_core::AudioMemoryCategory::Streams))
        .reserved_bytes;
    let path_storage = memory
        .usage(Some(acacia_audio_core::AudioMemoryCategory::Dsp))
        .reserved_bytes;
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(None, rings + reader + path_storage)
        .unwrap();
    assert!(matches!(
        driver.open(request()),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(driver.count.load(Ordering::Acquire), 0);
    assert!(driver.shared.state.lock().unwrap().receiver.is_empty());
    memory
        .set_limit(None, rings + 2 * reader + path_storage + 2 * 1024 * 4)
        .unwrap();
    let consumers = driver.open(request()).unwrap();
    driver.shutdown();
    assert_eq!(memory.usage(None).reserved_bytes, rings);
    drop(consumers);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
