use crate::{AudioRoute, PlaybackSession, SessionUpdate, VideoClip, VideoEventKind, VideoReadiness};
use acacia_app::App;
use acacia_audio::{
    Audio, AudioClock, AudioFade, AudioPlayOptions, AudioPlugin, AudioTimeStretchOptions, AudioWaveform,
    RuntimeAudioClip, engine::AudioState,
};
use acacia_core::AssetId;
use acacia_loader::AssetLoaderPlugin;
use acacia_loader::Handle;
use std::sync::Arc;
use std::time::{Duration, Instant};

const FRAMES: usize = 512;
const RATE: u32 = 48_000;
const BLOCK: Duration = Duration::from_nanos(FRAMES as u64 * 1_000_000_000 / RATE as u64);
const TEARDOWN_LIMIT: Duration = Duration::from_millis(50);
#[cfg(feature = "benchmarks")]
pub fn release_workload() {
    if cfg!(debug_assertions) {
        panic!("run this workload with --release");
    }
    let path = std::path::PathBuf::from(std::env::var_os("ACACIA_BENCH_FIXTURE").expect("prepared fixture directory"))
        .join("release.webm")
        .canonicalize()
        .unwrap();
    let media = std::fs::read(&path).unwrap();
    let clip = VideoClip::from_bytes_internal(&media).unwrap();
    assert_eq!((clip.width, clip.height), (1920, 1080));
    assert!(clip.audio_internal().is_some());
    acacia_benchmark_support::record_context("video-output-format", "1920x1080, audio, 512frames, 48000Hz");
    #[cfg(target_os = "macos")]
    {
        // The native audio render worker uses this QoS. A normal libtest
        // thread can inherit background scheduling and timer coalescing from
        // its launcher, which is not the production renderer's policy.
        // SAFETY: this changes only the calling qualification thread's QoS.
        let status = unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0) };
        assert_eq!(status, 0, "production render-worker QoS");
        println!("qualification driver QoS=USER_INTERACTIVE (native render-worker policy)");
    }
    run(&[media], 30, true);
}

pub(crate) fn run(media: &[Vec<u8>], cycles: usize, paced: bool) {
    let (completed, completion) = std::sync::mpsc::channel::<()>();
    let watchdog = std::thread::spawn(move || {
        let deadline = Duration::from_secs(if paced { 180 } else { 60 });
        if matches!(
            completion.recv_timeout(deadline),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        ) {
            eprintln!("video combined workload hang watchdog expired");
            std::process::abort();
        }
    });
    run_checked(media, cycles, paced);
    drop(completed);
    watchdog.join().expect("video combined workload watchdog");
}

fn run_checked(media: &[Vec<u8>], cycles: usize, paced: bool) {
    let budget = Arc::new(crate::decode::budget::DecodeBudget::for_host());
    let surfaces = 4;
    assert!(budget.max_decoders() >= surfaces as u32);
    let clips: Vec<_> = media
        .iter()
        .map(|bytes| VideoClip::from_bytes_internal(bytes).unwrap())
        .collect();
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    let tone = RuntimeAudioClip::generated(AudioWaveform::Sine, 220.0, 2.0, RATE).unwrap();
    let voices: Vec<_> = (0..4)
        .map(|index| {
            AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
                .play(
                    &tone,
                    &AudioPlayOptions {
                        looping: true,
                        volume: 0.02,
                        time_stretch: AudioTimeStretchOptions {
                            tempo: 0.75 + index as f32 * 0.125,
                            transpose_semitones: index as f32 + 1.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                )
                .unwrap()
        })
        .collect();
    let mut output = vec![0.0; FRAMES * 2];
    let mut max_render = Duration::ZERO;
    let mut over_budget = 0u64;
    let mut underruns = 0u64;
    let mut pictures = 0u64;
    let mut max_teardown = Duration::ZERO;
    let mut max_decoders = 0;
    let mut max_render_cpu = Duration::ZERO;
    let mut slow_blocks = Vec::with_capacity(cycles * 96);
    let mut slow_unloads = Vec::with_capacity(cycles);
    let started = paced.then(Instant::now);
    for cycle in 0..cycles {
        let mut sessions: Vec<_> = (0..surfaces)
            .map(|index| {
                let handle = Handle::new(AssetId::new());
                assert!(acacia_loader::engine::handle_set_loading(&handle));
                assert!(acacia_loader::engine::handle_set_loaded(
                    &handle,
                    clips[(cycle + index) % clips.len()].clone()
                ));
                let mut session = PlaybackSession::new(handle, format!("cycle-{cycle}-{index}"), Arc::clone(&budget));
                session.set_looping(true);
                session.play();
                session
            })
            .collect();
        let mut advanced = vec![false; surfaces];
        let mut seen = vec![false; surfaces];
        let mut paused = Vec::new();
        for block in 0..96 {
            let due = paced.then(|| Instant::now() + BLOCK);
            if block == 24 {
                for session in &mut sessions {
                    session.pause();
                }
            }
            if block == 25 {
                paused = sessions.iter().map(PlaybackSession::position).collect();
            }
            if block == 32 {
                for (session, position) in sessions.iter_mut().zip(&paused) {
                    assert_eq!(session.position(), *position, "paused soundtrack clock drifted");
                    session.play();
                }
            }
            if block == 48 {
                for session in &mut sessions {
                    session.seek(session.duration() * 0.5);
                }
            }
            if block == 72 {
                for session in &mut sessions {
                    session.set_speed(1.25);
                }
            }
            let audio = app.world.resource::<Audio>();
            let state = AudioState::of(&audio);
            let clock = app.world.resource::<AudioClock>();
            for (index, session) in sessions.iter_mut().enumerate() {
                let update = session.tick(BLOCK.as_secs_f64(), Some(route(state, &clock, index)));
                assert_playback_healthy(session, &update);
                advanced[index] |= session.position() > 0.01;
                if let Some(frame) = session.presented() {
                    assert!(frame.frame.pts.is_finite());
                    seen[index] = true;
                    pictures += 1;
                }
            }
            max_decoders = max_decoders.max(budget.live_decoders());
            assert!(budget.live_decoders() <= surfaces as u32);
            let cpu_start = if paced { thread_cpu_time() } else { None };
            let render_start = paced.then(Instant::now);
            state.render_into(&mut output).unwrap();
            if let Some(render_start) = render_start {
                let elapsed = render_start.elapsed();
                let cpu = thread_cpu_time()
                    .zip(cpu_start)
                    .map(|(end, start)| end.saturating_sub(start));
                max_render_cpu = max_render_cpu.max(cpu.unwrap_or_default());
                if elapsed > BLOCK {
                    slow_blocks.push((cycle, block, elapsed, cpu));
                }
                max_render = max_render.max(elapsed);
                over_budget += u64::from(elapsed > BLOCK);
            }
            assert!(output.iter().all(|sample| sample.is_finite()));
            if let Some(due) = due {
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
            } else {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert!(
            advanced.iter().all(|advanced| *advanced),
            "soundtrack cursors did not advance in cycle {cycle}"
        );
        assert!(seen.iter().all(|seen| *seen), "missing picture in cycle {cycle}");
        let teardown_cpu_start = if paced { thread_cpu_time() } else { None };
        let teardown_start = paced.then(Instant::now);
        let teardown_deadline = Instant::now() + Duration::from_secs(3);
        let mut stop_times = [Duration::ZERO; 4];
        let mut drop_times = [Duration::ZERO; 4];
        let render_time;
        {
            let audio = app.world.resource::<Audio>();
            let state = AudioState::of(&audio);
            let clock = app.world.resource::<AudioClock>();
            for (index, session) in sessions.iter_mut().enumerate() {
                let start = paced.then(Instant::now);
                underruns += session.audio_underrun_frames();
                session.stop();
                let update = session.tick(0.0, Some(route(state, &clock, index)));
                assert_playback_healthy(session, &update);
                stop_times[index] = start.map(|start| start.elapsed()).unwrap_or_default();
            }
            let start = paced.then(Instant::now);
            state.render_into(&mut output).unwrap();
            render_time = start.map(|start| start.elapsed()).unwrap_or_default();
        }
        for (index, session) in sessions.into_iter().enumerate() {
            let start = paced.then(Instant::now);
            drop(session);
            drop_times[index] = start.map(|start| start.elapsed()).unwrap_or_default();
        }
        let wait_start = paced.then(Instant::now);
        while budget.live_decoders() != 0 {
            assert!(
                Instant::now() < teardown_deadline,
                "scene teardown retained decoder leases"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        crate::worker::reap();
        if let Some(teardown_start) = teardown_start {
            let teardown = teardown_start.elapsed();
            max_teardown = max_teardown.max(teardown);
            if teardown > TEARDOWN_LIMIT {
                let cpu = thread_cpu_time()
                    .zip(teardown_cpu_start)
                    .map(|(end, start)| end.saturating_sub(start));
                slow_unloads.push((
                    cycle,
                    teardown,
                    cpu,
                    stop_times,
                    render_time,
                    drop_times,
                    wait_start.map(|start| start.elapsed()).unwrap_or_default(),
                ));
            }
        }
    }
    let stream_underruns;
    {
        let mut audio = app.world.resource_mut::<Audio>();
        let state = AudioState::of_mut(&mut audio);
        for voice in voices {
            state.stop(voice, AudioFade::IMMEDIATE).unwrap();
        }
        for _ in 0..3 {
            state.render_into(&mut output).unwrap();
        }
        assert!(
            output.iter().all(|sample| sample.abs() < 1e-6),
            "scene teardown left audible voices"
        );
        let diagnostics = state.diagnostics();
        assert_eq!(diagnostics.commands_dropped, 0);
        assert_eq!(diagnostics.voices_rejected, 0);
        assert_eq!(diagnostics.reclaim_overflow, 0);
        stream_underruns = diagnostics.stream_underrun_frames;
        if !paced {
            assert_eq!(stream_underruns, 0);
        }
    }
    app.shutdown().unwrap();
    if paced {
        println!(
            "combined workload: cycles={cycles}, surfaces={surfaces}, threads/decoder={}, stretched_voices=4, frames/block={FRAMES}, elapsed={:?}, pictures={pictures}, max_render={max_render:?}, budget={BLOCK:?}, overruns={over_budget}, video_underrun_frames={underruns}, mixer_stream_underrun_frames={stream_underruns}, max_decoders={max_decoders}, max_scene_teardown={max_teardown:?}, teardown_limit={TEARDOWN_LIMIT:?}",
            budget.threads_per_decoder().get(),
            started.map(|start| start.elapsed()).unwrap_or_default()
        );
        println!(
            "render thread CPU maximum={max_render_cpu:?}; slow renders (cycle, block, wall, thread CPU)={slow_blocks:?}; slow unloads (cycle, wall, thread CPU, stops, final render, drops, lease wait)={slow_unloads:?}"
        );
        #[cfg(feature = "benchmarks")]
        {
            use acacia_benchmark_support::{record_measurement, set_case};

            set_case("video.release-workload.callback");
            record_measurement("nanoseconds", max_render.as_secs_f64() * 1_000_000_000.0);
            set_case("video.release-workload.unload");
            record_measurement("nanoseconds", max_teardown.as_secs_f64() * 1_000_000_000.0);
            set_case("video.release-workload.deadline-misses");
            record_measurement("count", over_budget as f64);
            set_case("video.release-workload.underrun-frames");
            record_measurement("count", underruns as f64);
            set_case("video.release-workload.stream-underrun-frames");
            record_measurement("count", stream_underruns as f64);
        }
        assert_eq!(max_decoders, 4, "qualification must exercise four decoders");
    }
}

pub(crate) fn assert_playback_healthy(session: &PlaybackSession, update: &SessionUpdate) {
    assert_ne!(
        update.readiness,
        VideoReadiness::Failed,
        "playback failed: {:?}",
        session.last_error()
    );
    assert!(
        update
            .events
            .iter()
            .all(|event| !matches!(event, VideoEventKind::Error(_))),
        "playback error event: {:?}",
        update.events
    );
    assert!(
        session.last_error().is_none(),
        "retained playback error: {:?}",
        session.last_error()
    );
}

// Wall time remains the release gate. CPU time only distinguishes processor
// work from time descheduled or waiting when investigating a failed host run.
fn thread_cpu_time() -> Option<Duration> {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let mut value = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: clock_gettime writes to this valid timespec and retains no pointer.
        let result = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut value) };
        assert_eq!(result, 0, "qualification thread CPU clock unavailable");
        Some(Duration::new(
            value.tv_sec.try_into().unwrap(),
            value.tv_nsec.try_into().unwrap(),
        ))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

fn route<'a>(state: &'a AudioState, clock: &'a AudioClock, index: usize) -> AudioRoute<'a> {
    AudioRoute {
        state: Some(state),
        clock: Some(clock),
        voice: 0x8000_0000 | index as u32,
        settings: Default::default(),
    }
}
