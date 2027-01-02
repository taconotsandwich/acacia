use crate::VideoState;
use crate::workloads::audio_fixture::{audio_world, control_surface, device_markup, wait_for_voice, write_temp_video};
use acacia_audio::engine::AudioClockInternal as _;
use acacia_benchmark_support::{record_measurement, set_case};
use acacia_ecs::World;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use acacia_audio::{AUDIO_OUTPUT_PROBE_SAMPLE_RATE, AudioClock, AudioMixerSettings, AudioPlugin, audio_has_error};

const REQUESTED_OUTPUT_RATE: u32 = AUDIO_OUTPUT_PROBE_SAMPLE_RATE;
const VIDEO_AUDIO_RATE: u32 = 48_000;
const MAX_DRIFT_SECONDS: f64 = 0.025;
const RATE_MISMATCH_DURATION: Duration = Duration::from_secs(30);
const MINIMUM_RATE_MISMATCH_CURSOR_DURATION: Duration = Duration::from_secs(29);
const PAUSED_OBSERVATION_DURATION: Duration = Duration::from_millis(250);
const RESUMED_OBSERVATION_DURATION: Duration = Duration::from_secs(1);
/// The output blocks a paused voice still plays: the output prepares two blocks
/// ahead of the device besides the one the device is playing, and a pause
/// reaches only the blocks rendered after it.
const PAUSE_RUN_OUT_BLOCKS: u32 = 3;
const MULTI_MINUTE_WALL_DURATION: Duration = Duration::from_secs(125);
const MINIMUM_LOOPED_CURSOR_DURATION: Duration = Duration::from_secs(120);
const CURSOR_STABLE_DURATION: Duration = Duration::from_millis(50);
const POLL_INTERVAL: Duration = Duration::from_millis(2);

// A process opens one audio output: each app that adds `AudioPlugin` takes
// over its mixer, and the mismatch case reopens the device at another rate.
// The cases therefore play one at a time.
static DEVICE_LOCK: Mutex<()> = Mutex::new(());

struct DevicePlayback {
    app: acacia_app::App,
    entity: acacia_core::Entity,
    path: std::path::PathBuf,
    // Declared last so the app releases the output before the next case opens it.
    _device: MutexGuard<'static, ()>,
}

impl DevicePlayback {
    fn new(tag: &str, mismatch: bool) -> Self {
        // A failed case poisons the lock; recovering keeps it from failing the rest.
        let device = DEVICE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let path = write_temp_video(tag);
        // A prepared document names the video beside it, wherever the fixture
        // was copied to: `run` works in its folder.
        let source = match std::env::var_os("ACACIA_BENCH_FIXTURE") {
            Some(_) => format!("{tag}.webm"),
            None => path.to_string_lossy().into_owned(),
        };
        let (mut app, entity) = audio_world(&device_markup(&source));
        app.world.resource_mut::<AudioMixerSettings>().master.volume_db = -80.0;
        if mismatch {
            app.world.resource_mut::<AudioMixerSettings>().sample_rate = REQUESTED_OUTPUT_RATE;
        }
        app.add_plugin(AudioPlugin);
        wait_for_voice(&mut app);

        let output_rate = app.world.resource::<AudioClock>().dsp().sample_rate();
        if mismatch {
            assert_eq!(
                output_rate, REQUESTED_OUTPUT_RATE,
                "the device did not open at the requested mismatch rate"
            );
            assert_ne!(
                output_rate, VIDEO_AUDIO_RATE,
                "the mismatch test requires distinct voice and device rates"
            );
        }
        println!("{tag}: actual output rate {output_rate} Hz");

        let mut playback = Self {
            app,
            entity,
            path,
            _device: device,
        };
        wait_for_cursor_advance(&mut playback.app);
        playback
    }
}

impl Drop for DevicePlayback {
    fn drop(&mut self) {
        control_surface(&mut self.app, self.entity, |video, surface| video.stop(surface));
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            acacia_ui_mount::ui_extension_system(&mut self.app.world);
            let released = {
                let state = self.app.world.resource::<VideoState>();
                state
                    .sessions
                    .values()
                    .next()
                    .is_none_or(|session| session.audio.voice.is_none() && session.audio.retired_streams.is_empty())
            };
            if released || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(POLL_INTERVAL);
        }
        if std::env::var_os("ACACIA_BENCH_RUN").is_none() {
            std::fs::remove_file(&self.path).ok();
        }
    }
}

#[derive(Clone, Copy)]
struct CursorObservation {
    generation: u64,
    consumed_frames: u64,
    underrun_frames: u64,
    absolute_audio_seconds: f64,
    drift_seconds: f64,
    raw_gap_seconds: f64,
    observation_span_seconds: f64,
    video_position: f64,
    duration: f64,
}

fn cursor_observation(world: &World) -> Option<CursorObservation> {
    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next()?;
    let stream = session.audio.stream.as_ref()?;
    let cursor = stream.cursor()?;
    if !stream.is_primed() || cursor.generation != stream.generation() {
        return None;
    }

    let sample_rate = stream.sample_rate().max(1);
    let absolute_audio_seconds = session.audio.start_position + cursor.consumed_frames as f64 / f64::from(sample_rate);
    let duration = session.duration();
    let audio_position = absolute_audio_seconds.rem_euclid(duration);
    let video_position = session.position();
    let direct = (audio_position - video_position).abs();
    let drift_seconds = direct.min((duration - direct).abs());

    Some(CursorObservation {
        generation: cursor.generation,
        consumed_frames: cursor.consumed_frames,
        underrun_frames: session.audio_underrun_frames(),
        absolute_audio_seconds,
        drift_seconds,
        raw_gap_seconds: drift_seconds,
        observation_span_seconds: 0.0,
        video_position,
        duration,
    })
}

fn observe_after_tick(app: &mut acacia_app::App) -> Option<CursorObservation> {
    let before = cursor_observation(&app.world);
    let started = Instant::now();
    acacia_ui_mount::ui_extension_system(&mut app.world);
    let mut after = cursor_observation(&app.world)?;
    after.observation_span_seconds = started.elapsed().as_secs_f64();
    if let Some(before) = before.filter(|before| before.generation == after.generation) {
        // The device can consume more PCM while the update or observer is
        // descheduled. Compare video against the entire sampled interval,
        // retaining the unadjusted gap and wall span as separate measurements.
        let advance = (after.absolute_audio_seconds - before.absolute_audio_seconds).max(0.0);
        let lag = (after.absolute_audio_seconds - after.video_position).rem_euclid(after.duration);
        after.drift_seconds = (lag - advance).max(0.0).min(after.duration - lag);
    }
    Some(after)
}

fn wait_for_cursor_advance(app: &mut acacia_app::App) -> CursorObservation {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut initial = None;
    loop {
        if let Some(observation) = observe_after_tick(app) {
            let first = initial.get_or_insert(observation.consumed_frames);
            if observation.consumed_frames > *first {
                return observation;
            }
        }
        assert!(Instant::now() < deadline, "the real mixer voice cursor did not advance");
        std::thread::sleep(POLL_INTERVAL);
    }
}

fn wait_for_stable_cursor(app: &mut acacia_app::App) -> CursorObservation {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut last = cursor_observation(&app.world).expect("an active mixer voice cursor");
    let mut stable_since = Instant::now();
    loop {
        if let Some(observation) = observe_after_tick(app) {
            if observation.generation != last.generation || observation.consumed_frames != last.consumed_frames {
                last = observation;
                stable_since = Instant::now();
            } else if stable_since.elapsed() >= CURSOR_STABLE_DURATION {
                return observation;
            }
        }
        assert!(
            Instant::now() < deadline,
            "the mixer voice cursor did not settle after pause"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

fn observe_drift_for(
    app: &mut acacia_app::App,
    duration: Duration,
    case: &str,
    benchmark_case: &str,
) -> (f64, CursorObservation, CursorObservation, usize) {
    let first = wait_for_cursor_advance(app);
    let diagnostics_before =
        acacia_audio::engine::AudioState::of(&app.world.resource::<acacia_audio::Audio>()).diagnostics();
    let deadline = Instant::now() + duration;
    let mut last = first;
    let mut maximum = 0.0_f64;
    let mut maximum_raw_gap = 0.0_f64;
    let mut maximum_observation_span = 0.0_f64;
    let mut observations = 0_usize;

    while Instant::now() < deadline {
        if let Some(observation) = observe_after_tick(app) {
            maximum = maximum.max(observation.drift_seconds);
            maximum_raw_gap = maximum_raw_gap.max(observation.raw_gap_seconds);
            maximum_observation_span = maximum_observation_span.max(observation.observation_span_seconds);
            last = observation;
            observations += 1;
        }
        std::thread::sleep(POLL_INTERVAL);
    }

    assert!(observations > 0, "{case} made no drift observations");
    assert!(
        last.absolute_audio_seconds > first.absolute_audio_seconds,
        "{case} did not advance the real mixer voice cursor"
    );
    println!(
        "{case}: maximum observed drift {:.3} ms over {:.3} s (threshold {:.3} ms, {observations} observations, {} source-frame underruns)",
        maximum * 1_000.0,
        duration.as_secs_f64(),
        MAX_DRIFT_SECONDS * 1_000.0,
        last.underrun_frames.saturating_sub(first.underrun_frames)
    );
    println!(
        "{case}: maximum raw post-update gap {:.3} ms; maximum observation span {:.3} ms",
        maximum_raw_gap * 1_000.0,
        maximum_observation_span * 1_000.0
    );
    let diagnostics_after =
        acacia_audio::engine::AudioState::of(&app.world.resource::<acacia_audio::Audio>()).diagnostics();
    let missed = diagnostics_after
        .callback_deadline_misses
        .saturating_sub(diagnostics_before.callback_deadline_misses);
    println!("{case}: {missed} output deadline misses; diagnostics {diagnostics_after:?}");
    record_case_value(
        benchmark_case,
        "output-underrun-frames",
        "count",
        diagnostics_after
            .output_underrun_frames
            .saturating_sub(diagnostics_before.output_underrun_frames) as f64,
    );
    record_case_value(benchmark_case, "deadline-misses", "count", missed as f64);
    record_case_value(
        benchmark_case,
        "source-underrun-frames",
        "count",
        last.underrun_frames.saturating_sub(first.underrun_frames) as f64,
    );
    record_case_value(benchmark_case, "raw-gap", "nanoseconds", maximum_raw_gap * 1e9);
    record_case_value(
        benchmark_case,
        "observation-span",
        "nanoseconds",
        maximum_observation_span * 1e9,
    );
    assert!(!audio_has_error(), "the audio device reported a stream error");

    (maximum, first, last, observations)
}

fn output_sample_rate_mismatch_tracks_mixer_voice_cursor() {
    let mut playback = DevicePlayback::new("device-rate-mismatch", true);
    let (maximum, first, last, _) = observe_drift_for(
        &mut playback.app,
        RATE_MISMATCH_DURATION,
        "output sample-rate mismatch",
        "video.audio-sync.rate-mismatch",
    );
    let cursor_duration = last.absolute_audio_seconds - first.absolute_audio_seconds;
    let underrun_frames = last.underrun_frames.saturating_sub(first.underrun_frames);

    println!(
        "output sample-rate mismatch: voice rate {VIDEO_AUDIO_RATE} Hz, device rate {REQUESTED_OUTPUT_RATE} Hz, consumed {} source frames over {cursor_duration:.3} s (minimum {:.3} s), {underrun_frames} source-frame underruns",
        last.consumed_frames.saturating_sub(first.consumed_frames),
        MINIMUM_RATE_MISMATCH_CURSOR_DURATION.as_secs_f64()
    );
    record_case_value(
        "video.audio-sync.rate-mismatch",
        "cursor-duration",
        "nanoseconds",
        cursor_duration * 1e9,
    );

    record_drift(maximum);
}

fn pause_resume_holds_and_continues_mixer_voice_cursor() {
    let mut playback = DevicePlayback::new("device-pause-resume", false);
    let run_out_seconds =
        f64::from(PAUSE_RUN_OUT_BLOCKS * playback.app.world.resource::<AudioMixerSettings>().buffer_size)
            / f64::from(playback.app.world.resource::<AudioClock>().dsp().sample_rate());
    let maximum_held_drift = MAX_DRIFT_SECONDS + run_out_seconds;
    control_surface(&mut playback.app, playback.entity, |video, surface| {
        video.pause(surface)
    });
    acacia_ui_mount::ui_extension_system(&mut playback.app.world);
    let held = wait_for_stable_cursor(&mut playback.app);

    let deadline = Instant::now() + PAUSED_OBSERVATION_DURATION;
    let mut maximum_paused_movement = 0_u64;
    let mut held_drift = held.drift_seconds;
    let mut observations = 0_usize;
    while Instant::now() < deadline {
        if let Some(observation) = observe_after_tick(&mut playback.app) {
            assert_eq!(
                observation.generation, held.generation,
                "pause changed the mixer cursor generation"
            );
            maximum_paused_movement =
                maximum_paused_movement.max(observation.consumed_frames.saturating_sub(held.consumed_frames));
            held_drift = held_drift.max(observation.drift_seconds);
            observations += 1;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    assert!(observations > 0, "pause made no cursor observations");
    let maximum_paused_movement_seconds = maximum_paused_movement as f64 / f64::from(VIDEO_AUDIO_RATE);
    println!(
        "pause and resume: maximum paused cursor movement {:.3} ms over {:.3} s (threshold {:.3} ms)",
        maximum_paused_movement_seconds * 1_000.0,
        PAUSED_OBSERVATION_DURATION.as_secs_f64(),
        1_000.0 / f64::from(VIDEO_AUDIO_RATE)
    );
    record_case_value(
        "video.audio-sync.pause-resume",
        "paused-movement-samples",
        "count",
        maximum_paused_movement as f64,
    );
    println!(
        "pause and resume: maximum held drift {:.3} ms (threshold {:.3} ms, {:.3} ms of it the prepared output)",
        held_drift * 1_000.0,
        maximum_held_drift * 1_000.0,
        run_out_seconds * 1_000.0
    );
    record_case_value(
        "video.audio-sync.pause-resume",
        "held-drift-excess",
        "nanoseconds",
        (held_drift - run_out_seconds).max(0.0) * 1e9,
    );

    control_surface(&mut playback.app, playback.entity, |video, surface| video.play(surface));
    acacia_ui_mount::ui_extension_system(&mut playback.app.world);
    let resume_deadline = Instant::now() + Duration::from_secs(5);
    let resumed = loop {
        if let Some(observation) = observe_after_tick(&mut playback.app)
            && observation.consumed_frames > held.consumed_frames
        {
            break observation;
        }
        assert!(
            Instant::now() < resume_deadline,
            "the mixer voice cursor did not continue after resume"
        );
        std::thread::sleep(POLL_INTERVAL);
    };
    assert_eq!(
        resumed.generation, held.generation,
        "resume changed the mixer cursor generation"
    );
    assert!(
        resumed.consumed_frames > held.consumed_frames,
        "the mixer cursor did not continue after resume"
    );
    let resume_jump = resumed.absolute_audio_seconds - held.absolute_audio_seconds;
    println!(
        "pause and resume: first observed resume advance {:.3} ms (threshold {:.3} ms)",
        resume_jump * 1_000.0,
        MAX_DRIFT_SECONDS * 1_000.0
    );
    record_case_value(
        "video.audio-sync.pause-resume",
        "resume-jump",
        "nanoseconds",
        resume_jump.max(0.0) * 1e9,
    );

    let (maximum_drift, _, _, resumed_observations) = observe_drift_for(
        &mut playback.app,
        RESUMED_OBSERVATION_DURATION,
        "pause and resume",
        "video.audio-sync.pause-resume",
    );
    assert!(resumed_observations > 0);

    record_drift(maximum_drift);
}

fn repeated_seek_lands_video_on_mixer_voice_cursor() {
    const SEEK_COUNT: usize = 24;

    let mut playback = DevicePlayback::new("device-repeated-seek", false);
    let mut maximum_drift = 0.0_f64;
    let mut maximum_landing_advance = 0.0_f64;
    let mut observations = 0_usize;

    for index in 0..SEEK_COUNT {
        let target = 0.01 + ((index * 37) % 170) as f64 / 1_000.0;
        let previous_generation = playback
            .app
            .world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .and_then(|session| session.audio.stream.as_ref())
            .expect("audio stream")
            .generation();
        control_surface(&mut playback.app, playback.entity, |video, surface| {
            video.seek(surface, target)
        });

        let deadline = Instant::now() + Duration::from_secs(5);
        let landed = loop {
            if let Some(observation) = observe_after_tick(&mut playback.app)
                && observation.generation != previous_generation
                && observation.consumed_frames > 0
            {
                break observation;
            }
            assert!(
                Instant::now() < deadline,
                "seek {index} did not prime and advance a new cursor generation"
            );
            std::thread::sleep(POLL_INTERVAL);
        };

        let landing_advance = landed.absolute_audio_seconds - target;
        maximum_landing_advance = maximum_landing_advance.max(landing_advance);
        maximum_drift = maximum_drift.max(landed.drift_seconds);
        observations += 1;
    }

    assert_eq!(observations, SEEK_COUNT, "not every seek was observed");
    println!(
        "repeated seek: maximum observed drift {:.3} ms across {SEEK_COUNT} playing seeks (threshold {:.3} ms); maximum first-observed advance {:.3} ms",
        maximum_drift * 1_000.0,
        MAX_DRIFT_SECONDS * 1_000.0,
        maximum_landing_advance * 1_000.0
    );
    assert!(!audio_has_error(), "the audio device reported a stream error");

    record_case_value(
        "video.audio-sync.seek",
        "landing-advance",
        "nanoseconds",
        maximum_landing_advance * 1e9,
    );
    record_drift(maximum_drift);
}

fn multi_minute_looping_tracks_mixer_voice_cursor_without_accumulating_drift() {
    let mut playback = DevicePlayback::new("device-multi-minute-loop", false);
    let (maximum, first, last, observations) = observe_drift_for(
        &mut playback.app,
        MULTI_MINUTE_WALL_DURATION,
        "multi-minute looping",
        "video.audio-sync.looping",
    );
    let cursor_duration = last.absolute_audio_seconds - first.absolute_audio_seconds;
    let clip_duration = playback
        .app
        .world
        .resource::<VideoState>()
        .sessions
        .values()
        .next()
        .expect("session")
        .duration();
    let loops = cursor_duration / clip_duration;

    println!(
        "multi-minute looping: cursor advanced {:.3} s across {:.1} loops in {observations} observations (minimum {:.3} s)",
        cursor_duration,
        loops,
        MINIMUM_LOOPED_CURSOR_DURATION.as_secs_f64()
    );
    record_case_value(
        "video.audio-sync.looping",
        "cursor-duration",
        "nanoseconds",
        cursor_duration * 1e9,
    );

    record_drift(maximum);
}

pub fn run() {
    if let Some(fixture) = std::env::var_os("ACACIA_BENCH_FIXTURE") {
        std::env::set_current_dir(fixture).expect("the prepared fixture folder");
    }
    set_case("video.audio-sync.rate-mismatch");
    output_sample_rate_mismatch_tracks_mixer_voice_cursor();
    set_case("video.audio-sync.pause-resume");
    pause_resume_holds_and_continues_mixer_voice_cursor();
    set_case("video.audio-sync.seek");
    repeated_seek_lands_video_on_mixer_voice_cursor();
    set_case("video.audio-sync.looping");
    multi_minute_looping_tracks_mixer_voice_cursor_without_accumulating_drift();
}

fn record_case_value(case: &str, suffix: &str, metric: &str, value: f64) {
    set_case(&format!("{case}.{suffix}"));
    record_measurement(metric, value);
    set_case(case);
}

fn record_drift(maximum_seconds: f64) {
    record_measurement("nanoseconds", maximum_seconds * 1_000_000_000.0);
}

pub fn prepare(directory: &std::path::Path) {
    super::audio_fixture::prepare_audio_sync(directory);
}
