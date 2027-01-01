use super::*;
use acacia_audio_core::engine::RawId as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Debug, Default)]
struct Voice {
    finished: AtomicBool,
    stopped: AtomicBool,
    finish_calls: AtomicUsize,
    resizes: AtomicUsize,
}

impl AudioPcmStreamCompletionState for Arc<Voice> {
    fn voice_finished(&self) -> bool {
        self.finished.load(Ordering::Relaxed)
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    fn playback_state(&self) -> AudioRenderState {
        AudioRenderState::Playing
    }

    fn position_seconds(&self) -> f64 {
        0.0
    }
}

#[derive(Debug)]
struct Backend(Arc<Voice>);

impl AudioPcmStreamBackend for Backend {
    fn voice(&self) -> AudioVoiceId {
        AudioVoiceId::from_raw(7)
    }

    fn format(&self) -> AudioPcmFormat {
        AudioPcmFormat {
            sample_rate: 48_000,
            channels: 4,
        }
    }

    fn capacity_frames(&self) -> usize {
        64
    }

    fn buffered_frames(&self) -> usize {
        16
    }

    fn underrun_frames(&self) -> u64 {
        0
    }

    fn generation(&self) -> u64 {
        1
    }

    fn cursor(&self) -> Option<AudioStreamCursor> {
        None
    }

    fn completion(&self) -> AudioPcmStreamCompletion {
        AudioPcmStreamCompletion::new(Arc::clone(&self.0))
    }

    fn write_interleaved(&mut self, samples: &[f32]) -> usize {
        samples.len() / 4
    }

    fn try_resize_buffer(&mut self, _capacity_frames: usize) -> Result<bool, AudioError> {
        self.0.resizes.fetch_add(1, Ordering::Relaxed);
        Ok(false)
    }

    fn flush(&mut self) -> u64 {
        2
    }

    fn finish(&mut self) {
        self.0.finish_calls.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn stream_options_take_up_to_64_channels() {
    for (channels, valid) in [(1, true), (64, true), (65, false), (0, false)] {
        let options = AudioPcmStreamOptions {
            channels,
            latency_ms: 1,
            ..Default::default()
        };
        assert_eq!(options.validate().is_ok(), valid, "{channels} channels");
    }
}

#[test]
fn the_completion_reports_the_voice_state() {
    let voice = Arc::new(Voice::default());
    let completion = Backend(Arc::clone(&voice)).completion();
    assert!(!completion.stopped());
    assert!(!completion.voice_finished());
    voice.stopped.store(true, Ordering::Relaxed);
    assert!(completion.stopped());
}

#[test]
fn a_resize_reports_the_backend_answer_and_refuses_finished_streams() {
    let voice = Arc::new(Voice::default());
    let mut stream = crate::engine::pcm_stream_from_backend(Backend(Arc::clone(&voice)));
    assert!(!stream.try_resize_buffer(32).unwrap());
    assert!(stream.try_resize_buffer(0).is_err());
    assert!(stream.try_resize_buffer(1_048_576 / 4 + 1).is_err());
    assert_eq!(voice.resizes.load(Ordering::Relaxed), 1);
    stream.finish();
    assert!(stream.try_resize_buffer(32).is_err());
    assert_eq!(voice.resizes.load(Ordering::Relaxed), 1);
}

#[test]
fn dropping_a_stream_finishes_its_voice() {
    let voice = Arc::new(Voice::default());
    let stream = crate::engine::pcm_stream_from_backend(Backend(Arc::clone(&voice)));
    assert_eq!(voice.finish_calls.load(Ordering::Relaxed), 0);
    drop(stream);
    assert_eq!(voice.finish_calls.load(Ordering::Relaxed), 1);
}
