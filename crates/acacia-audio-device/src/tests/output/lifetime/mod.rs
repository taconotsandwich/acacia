use super::*;
use crate::AudioConfig;
use acacia_audio_mixer::mixer::diagnostics::AudioDiagnostics;
use crate::state::AudioRuntimeControl;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

struct ThreadBound {
    thread: std::thread::ThreadId,
    dropped: Arc<AtomicBool>,
    _not_send: Rc<()>,
}

#[test]
fn scheduled_service_runs_on_its_owner_and_shutdown_cancels_the_deadline() {
    let (events, incoming) = crossbeam_channel::bounded(1);
    let (report, observed) = crossbeam_channel::bounded(1);
    let (owner, (), requests) = ThreadOwner::spawn_event_service(
        "test-owner-timer",
        move || Ok(((std::thread::current().id(), false), (), incoming)),
        |_, (): ()| {},
        move |(thread, pending), event: Option<std::time::Duration>| {
            assert_eq!(*thread, std::thread::current().id());
            if let Some(delay) = event {
                *pending = true;
                return Some(std::time::Instant::now() + delay);
            }
            if std::mem::take(pending) {
                report.send(()).unwrap();
            }
            None
        },
        std::convert::identity::<String>,
    )
    .unwrap();
    drop(requests);
    events.send(std::time::Duration::from_millis(10)).unwrap();
    observed
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    events.send(std::time::Duration::from_secs(3600)).unwrap();
    drop(owner);
    assert!(
        observed
            .recv_timeout(std::time::Duration::from_secs(1))
            .is_err()
    );
    assert!(events.send(std::time::Duration::ZERO).is_err());
}

impl Drop for ThreadBound {
    fn drop(&mut self) {
        assert_eq!(self.thread, std::thread::current().id());
        self.dropped.store(true, Ordering::Release);
    }
}

#[test]
fn event_service_keeps_handling_notifications_after_its_request_sender_is_dropped() {
    let (send_event, events) = crossbeam_channel::bounded(1);
    let (report, observed) = crossbeam_channel::bounded(1);
    let (owner, (), requests) = ThreadOwner::spawn_event_service(
        "test-session-events",
        move || Ok((std::thread::current().id(), (), events)),
        |_, (): ()| {},
        move |creator, event| {
            assert_eq!(*creator, std::thread::current().id());
            if let Some(event) = event {
                report.send(event).unwrap();
            }
            None
        },
        std::convert::identity::<String>,
    )
    .unwrap();
    drop(requests);
    send_event.send(42u32).unwrap();
    assert_eq!(
        observed
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap(),
        42
    );
    drop(owner);
    assert!(send_event.send(0).is_err());
}

#[test]
fn owner_releases_thread_bound_resource_before_shutdown_returns() {
    let dropped = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&dropped);
    let (owner, thread) = ThreadOwner::spawn("test-owner", move || {
        let thread = std::thread::current().id();
        Ok((
            ThreadBound {
                thread,
                dropped,
                _not_send: Rc::new(()),
            },
            thread,
        ))
    })
    .unwrap();
    assert_ne!(thread, std::thread::current().id());
    assert!(!observed.load(Ordering::Acquire));
    drop(owner);
    assert!(observed.load(Ordering::Acquire));
}

#[test]
fn failed_initialization_returns_its_error_and_releases_partial_resources() {
    let dropped = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&dropped);
    let result = ThreadOwner::spawn::<ThreadBound, ()>("test-owner", move || {
        let _partial = ThreadBound {
            thread: std::thread::current().id(),
            dropped,
            _not_send: Rc::new(()),
        };
        Err("device unavailable".into())
    });
    assert!(matches!(result, Err(error) if error == "device unavailable"));
    assert!(observed.load(Ordering::Acquire));
}

#[test]
fn failed_startup_preserves_structured_memory_budget_errors() {
    let result = ThreadOwner::spawn_event_service(
        "test-budget-admission",
        || {
            Err::<((), (), crossbeam_channel::Receiver<()>), _>(
                acacia_audio_core::AudioError::MemoryBudget {
                    category: Some(acacia_audio_core::AudioMemoryCategory::Streams),
                    requested: 4096,
                    available: 1024,
                },
            )
        },
        |_: &mut (), (): ()| {},
        |_, _: Option<()>| None,
        acacia_audio_core::AudioError::Device,
    );
    assert!(matches!(
        result,
        Err(acacia_audio_core::AudioError::MemoryBudget {
            category: Some(acacia_audio_core::AudioMemoryCategory::Streams),
            requested: 4096,
            available: 1024,
        })
    ));
}

#[test]
fn service_requests_preserve_thread_bound_state_across_a_failed_operation() {
    type Request = (
        bool,
        std::sync::mpsc::SyncSender<Result<usize, &'static str>>,
    );
    let dropped = Arc::new(AtomicBool::new(false));
    let observed = dropped.clone();
    let (owner, thread, requests) = ThreadOwner::spawn_service(
        "test-device-service",
        move || {
            let thread = std::thread::current().id();
            Ok((
                (
                    ThreadBound {
                        thread,
                        dropped,
                        _not_send: Rc::new(()),
                    },
                    0usize,
                ),
                thread,
            ))
        },
        |(bound, count), (succeed, reply): Request| {
            assert_eq!(bound.thread, std::thread::current().id());
            let result = if succeed {
                *count += 1;
                Ok(*count)
            } else {
                Err("device failed")
            };
            reply.send(result).unwrap();
        },
    )
    .unwrap();
    assert_ne!(thread, std::thread::current().id());
    for (succeed, expected) in [(true, Ok(1)), (false, Err("device failed")), (true, Ok(2))] {
        let (reply, response) = std::sync::mpsc::sync_channel(1);
        requests.send((succeed, reply)).unwrap();
        assert_eq!(
            response
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap(),
            expected
        );
    }
    assert!(!observed.load(Ordering::Acquire));
    drop(owner);
    assert!(observed.load(Ordering::Acquire));
}

#[test]
#[ignore = "requires a real default audio output device"]
fn repeated_device_ownership_stops_callbacks_and_releases_playing_sources() {
    check_device_cycles(512, false);
}

#[test]
#[ignore = "requires a default output device supporting 256-frame buffers"]
fn instrument_buffers_bound_command_lead_and_meet_output_deadlines() {
    check_device_cycles(256, true);
}

fn check_device_cycles(buffer_size: u32, check_deadlines: bool) {
    use crate::state::RuntimeAudioCommand;
    use crate::{AudioCommand, VoiceSource, VoiceStart};
    use acacia_audio_core::VoiceId;
    use std::time::Duration;

    for cycle in 0..3 {
        let config = AudioConfig {
            buffer_size,
            physical_voices: 2,
            ..Default::default()
        };
        let diagnostics = AudioDiagnostics::default();
        let control = AudioRuntimeControl::new(Default::default());
        let generation = control.begin_generation();
        let (owner, resources) =
            crate::output::open_output(&config, diagnostics.clone(), control, None)
                .expect("open the default device on its owner thread");
        let samples: Arc<[f32]> = vec![0.0; 96_000].into();
        let weak = Arc::downgrade(&samples);
        let monitor = crate::VoiceMonitor::default();
        let submitted = resources.clock.current_samples();
        resources
            .commands
            .try_send(RuntimeAudioCommand {
                generation,
                command: AudioCommand::PlayVoice {
                    voice_id: VoiceId(1),
                    source: VoiceSource::Buffer,
                    clip_data: samples,
                    clip_sample_rate: 48_000,
                    clip_channels: 1,
                    start: VoiceStart {
                        monitor: Some(monitor.clone()),
                        ..Default::default()
                    },
                },
            })
            .unwrap();
        std::thread::sleep(Duration::from_millis(150));
        assert!(resources.clock.current_samples() > 0);
        assert_eq!(monitor.read().state, crate::PlaybackState::Playing);
        let latency = monitor.read().dsp_sample.saturating_sub(submitted);
        drop(owner);
        let stopped = resources.clock.current_samples();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(resources.clock.current_samples(), stopped);
        assert!(
            weak.upgrade().is_none(),
            "shutdown must release the active clip"
        );
        eprintln!(
            "device cycle {cycle}: requested {buffer_size} frames, {} Hz, {stopped} samples, command lead {latency} samples, {:?}",
            resources.clock.sample_rate(),
            diagnostics.snapshot()
        );
        if check_deadlines {
            assert!(
                latency <= u64::from(buffer_size) * 2,
                "command exceeded two output buffers"
            );
            assert_eq!(
                diagnostics.snapshot().callback_deadline_misses,
                0,
                "output missed a deadline"
            );
            assert_eq!(
                diagnostics.snapshot().output_underrun_frames,
                0,
                "output ran out of PCM"
            );
        }
    }
}
