use super::DspClock;
use crate::clock::dsp_clock::DspClockInternal;

#[test]
fn starts_at_zero() {
    let clock = DspClock::new(48000);
    assert_eq!(clock.current_samples(), 0);
    #[cfg(target_arch = "wasm32")]
    assert!(
        matches!(clock.resume_session(), Err(acacia_audio_core::AudioError::Device(reason))
        if reason == "no browser output owns this audio session")
    );
}

#[test]
fn advance_increments() {
    let clock = DspClock::new(48000);
    clock.advance(480);
    assert_eq!(clock.current_samples(), 480);
}

#[test]
fn advance_accumulates() {
    let clock = DspClock::new(48000);
    clock.advance(480);
    clock.advance(480);
    assert_eq!(clock.current_samples(), 960);
}

#[test]
fn pause_prevents_advance() {
    let clock = DspClock::new(48000);
    clock.set_paused(true);
    clock.advance(480);
    assert_eq!(clock.current_samples(), 0);
}

#[test]
fn resume_works() {
    let clock = DspClock::new(48000);
    clock.set_paused(true);
    clock.advance(480);
    clock.set_paused(false);
    clock.advance(480);
    assert_eq!(clock.current_samples(), 480);
}

#[test]
fn seconds_accuracy() {
    let clock = DspClock::new(48000);
    clock.advance(48000);
    let seconds = clock.current_seconds();
    assert!((seconds - 1.0).abs() < f64::EPSILON);
}

#[test]
fn samples_from_seconds_round_trip() {
    let clock = DspClock::new(48000);
    assert_eq!(clock.samples_from_seconds(1.0), 48000);
}

#[test]
fn is_paused_reflects_state() {
    let clock = DspClock::new(48000);
    assert!(!clock.is_paused());
    clock.set_paused(true);
    assert!(clock.is_paused());
}

#[test]
fn output_latency_is_zero_until_a_stream_reports_it_and_stays_off_the_render_copy() {
    let clock = DspClock::new(48_000);
    assert_eq!(clock.output_latency_frames(), 0);
    clock.set_output_latency_frames(768);
    assert_eq!(clock.output_latency_frames(), 768);
    assert_eq!(clock.output_latency_seconds(), 0.016);
    assert_eq!(clock.render_clock().output_latency_frames(), 0);
}

struct FailedSession;

impl super::SessionRuntime for FailedSession {
    fn state(&self) -> crate::AudioSessionState {
        crate::AudioSessionState::Unavailable
    }

    fn error(&self) -> Option<String> {
        Some("device lost".to_owned())
    }

    fn resume(self: std::sync::Arc<Self>) -> Result<(), acacia_audio_core::AudioError> {
        Ok(())
    }

    fn suspended(&self) -> bool {
        false
    }

    fn output_mode_changed(&self) {}
}

#[test]
fn session_error_reports_only_what_the_platform_session_reports() {
    let clock = DspClock::new(48_000);
    assert_eq!(clock.session_error(), None);
    assert_eq!(clock.session_state(), crate::AudioSessionState::Active);
    clock.session_runtime(|_| std::sync::Arc::new(FailedSession));
    assert_eq!(clock.session_error().as_deref(), Some("device lost"));
    assert_eq!(clock.session_state(), crate::AudioSessionState::Unavailable);
}

#[test]
fn clock_waker_fires_only_when_pause_or_manual_mode_changes() {
    struct Count(std::sync::atomic::AtomicUsize);
    impl std::task::Wake for Count {
        fn wake(self: std::sync::Arc<Self>) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    let clock = DspClock::new(48_000);
    let wakes = std::sync::Arc::new(Count(std::sync::atomic::AtomicUsize::new(0)));
    clock.set_waker(Some(std::task::Waker::from(std::sync::Arc::clone(&wakes))));

    clock.set_paused(false);
    assert_eq!(wakes.0.load(std::sync::atomic::Ordering::SeqCst), 0);

    clock.set_paused(true);
    assert_eq!(wakes.0.load(std::sync::atomic::Ordering::SeqCst), 1);
    clock.set_paused(true);
    assert_eq!(wakes.0.load(std::sync::atomic::Ordering::SeqCst), 1);

    clock.set_paused(false);
    assert_eq!(wakes.0.load(std::sync::atomic::Ordering::SeqCst), 2);

    clock.render_clock().set_manual_output(true);
    assert_eq!(wakes.0.load(std::sync::atomic::Ordering::SeqCst), 3);
}
