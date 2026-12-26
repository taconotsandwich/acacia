use super::*;
use acacia_audio_mixer::{AudioOutputMode, config::AudioMixerSettings};
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;

#[path = "worker_web.rs"]
mod web;

#[test]
fn worker_refusal_keeps_manual_output_usable_and_retry_releases_its_context() {
    let control = crate::runtime_control::AudioRuntimeControl::new(Default::default());
    let config = AudioMixerSettings {
        output_mode: AudioOutputMode::Manual,
        physical_voices: 2,
        virtual_voices: 4,
        buffer_size: 8,
        ..Default::default()
    };
    let (stream, _) =
        super::super::AudioOutputStream::open(&config, AudioDiagnostics::default(), control.clone(), None).unwrap();
    let memory = control.memory.clone();
    let before = memory.usage(None).reserved_bytes;
    memory.set_limit(None, before).unwrap();
    assert!(matches!(RenderWorker::start(stream.access.clone()), Err(error)
        if error.kind() == cpal::ErrorKind::BackendError));
    assert_eq!(memory.usage(None).reserved_bytes, before);
    stream.access.render_into(&mut [0.0; 16]).unwrap();
    assert_eq!(stream.access.clock.current_samples(), 8);
    let bytes = acacia_audio_core::memory::arc_storage_bytes::<control::WorkerControl>() as u64;
    memory.set_limit(None, before + bytes).unwrap();
    let worker = RenderWorker::start(stream.access.clone()).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, before + bytes);
    drop(worker);
    assert_eq!(memory.usage(None).reserved_bytes, before);
    stream.access.render_into(&mut [0.0; 16]).unwrap();
    assert_eq!(stream.access.clock.current_samples(), 16);
    drop(stream);
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > 0 && retained < before);
    drop(control);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn idle_worker_parks_without_polling_and_wakes_on_commands_updates_clock_and_mode() {
    use acacia_audio_mixer::{
        command::AudioCommand,
        mixer::graph::{BusGraph, config::PreparedConfig},
        state::RuntimeAudioCommand,
    };
    use std::time::{Duration, Instant};

    fn wait_for(message: &str, mut predicate: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if predicate() {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(predicate(), "{message}");
    }

    let control = crate::runtime_control::AudioRuntimeControl::new(Default::default());
    let generation = control.begin_generation();
    let config = AudioMixerSettings {
        output_mode: AudioOutputMode::Manual,
        physical_voices: 2,
        virtual_voices: 4,
        buffer_size: 8,
        ..Default::default()
    };
    let (stream, resources) =
        super::super::AudioOutputStream::open(&config, AudioDiagnostics::default(), control.clone(), None).unwrap();
    resources.clock.set_paused(true);
    let wake = stream.access.producer.lock().unwrap().wake.clone();
    let worker = RenderWorker::start(stream.access.clone()).unwrap();
    wait_for("initial worker turn did not settle", || worker.turns() >= 1);

    // Leaving manual mode wakes the worker; while paused it must then rest
    // indefinitely without a 1 ms poll timer. Comparing new turns against new
    // wake notifications avoids racing an in-flight turn from leave_manual's
    // two wake notifications.
    let base_wakes = wake.snapshot();
    let base_turns = worker.turns();
    stream.access.leave_manual();
    wait_for("leaving manual mode did not wake the render worker", || {
        resources.clock.output_latency_frames() == 8
    });
    std::thread::sleep(Duration::from_millis(60));
    let new_wakes = wake.snapshot().wrapping_sub(base_wakes) as u64;
    let new_turns = worker.turns() - base_turns;
    assert!(
        new_turns <= new_wakes + 1,
        "idle render worker must not poll on a timer: {new_turns} turns for {new_wakes} wakes"
    );

    // Unpausing the clock wakes the worker to prepare blocks ahead of playback,
    // and once its blocks are full it parks again without polling turns. Running
    // this before any test-side producer lock prevents a WouldBlock backoff turn
    // from spanning the measurement baseline.
    let base_wakes = wake.snapshot();
    let base_turns = worker.turns();
    resources.clock.set_paused(false);
    wait_for("resuming clock did not wake the render worker to render blocks", || {
        worker.turns() > base_turns && resources.clock.output_latency_frames() == 24
    });
    std::thread::sleep(Duration::from_millis(60));
    let new_wakes = wake.snapshot().wrapping_sub(base_wakes) as u64;
    let new_turns = worker.turns() - base_turns;
    assert!(
        new_turns <= new_wakes + 1,
        "render worker with full prepared blocks must park without polling: {new_turns} turns for {new_wakes} wakes"
    );

    // Sending a command on the initial queue wakes the parked worker even when
    // prepared blocks are already full.
    let before_command = worker.turns();
    resources
        .commands
        .try_send(RuntimeAudioCommand {
            generation,
            command: AudioCommand::SetMasterVolume { volume: 0.25 },
        })
        .unwrap();
    wait_for("queued command did not wake the parked render worker", || {
        worker.turns() > before_command
            && (stream.access.producer.lock().unwrap().master_volume() - 0.25).abs() < f32::EPSILON
    });

    // Replacing the runtime queue through RuntimeMailbox wakes the worker, and
    // attaching control.render_waker() lets the new sender wake it too.
    let limits = control.render_resources().unwrap().limits;
    let mut prepared_config = PreparedConfig::new(&config, &control.memory).unwrap();
    prepared_config.set_sample_rate(resources.clock.sample_rate());
    let graph = BusGraph::from_config(&prepared_config, &limits, &control.memory).unwrap();
    let (next_tx, next_rx) = crate::output::runtime_channel(8);
    next_tx.set_waker(control.render_waker().expect("published render waker"));
    let next_generation = control.begin_generation();
    let before_update = worker.turns();
    control.updates.publish(next_generation, next_rx, graph);
    next_tx
        .try_send(RuntimeAudioCommand {
            generation: next_generation,
            command: AudioCommand::SetMasterVolume { volume: 0.5 },
        })
        .unwrap();
    wait_for(
        "runtime update and replacement sender did not wake the render worker",
        || {
            worker.turns() > before_update
                && (stream.access.producer.lock().unwrap().master_volume() - 0.5).abs() < f32::EPSILON
        },
    );

    // Retiring the generation wakes the worker so active state resets at once.
    let before_retire = worker.turns();
    control.retire(next_generation);
    wait_for("retiring generation did not wake the render worker", || {
        worker.turns() > before_retire
            && (stream.access.producer.lock().unwrap().master_volume() - 1.0).abs() < f32::EPSILON
    });

    // Platform session suspension and resumption also wake the worker to run a turn.
    let session = crate::session::Session::for_clock(&resources.clock);
    let before_session = worker.turns();
    session.interrupted(crate::session::AudioSessionReason::Interruption);
    wait_for("session interruption did not wake the render worker", || {
        worker.turns() > before_session
    });

    drop(worker);
    drop(stream);
}

#[test]
fn main_thread_web_scheduler_coalesces_wakes_and_leaves_no_timer_when_idle() {
    use crate::output::mode::PumpWait;

    let mut scheduler = MainThreadScheduler::default();

    // Initial pump that settles into Indefinite with no wake leaves no timer armed.
    assert!(scheduler.begin_pump());
    assert_eq!(scheduler.finish_pump(PumpWait::Indefinite), None);

    // Repeated wakes before the single-shot timeout runs coalesce into one 0 ms timer.
    assert_eq!(scheduler.on_wake(), Some(0));
    assert_eq!(scheduler.on_wake(), None);
    assert_eq!(scheduler.on_wake(), None);

    // A wake arriving while pump() is running reschedules one immediate turn on finish.
    assert!(scheduler.begin_pump());
    assert_eq!(scheduler.on_wake(), None);
    assert_eq!(
        scheduler.finish_pump(PumpWait::Indefinite),
        Some(0),
        "a wake during pump must schedule another single-shot turn instead of going idle"
    );

    // Immediate and Backoff pump outcomes arm 0 ms and 2 ms single-shot timers.
    assert!(scheduler.begin_pump());
    assert_eq!(scheduler.finish_pump(PumpWait::Immediate), Some(0));
    assert!(scheduler.begin_pump());
    assert_eq!(scheduler.finish_pump(PumpWait::Backoff), Some(2));

    // Stopping cancels a pending timer and ignores subsequent wakes.
    assert!(scheduler.stop());
    assert!(!scheduler.stop());
    assert_eq!(scheduler.on_wake(), None);
    assert!(!scheduler.begin_pump());
}
