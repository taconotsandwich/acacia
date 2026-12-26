use super::*;

fn queued_worker() -> (Worker, Receiver<Grain>, Arc<Mutex<ScrubStatus>>) {
    let (sender, receiver) = channel();
    let status = Arc::new(Mutex::new(ScrubStatus {
        workers: 1,
        ..ScrubStatus::default()
    }));
    let worker = Worker {
        grains: Some(sender),
        thread: None,
        status: status.clone(),
    };
    (worker, receiver, status)
}

fn grain() -> Grain {
    Grain {
        file: PathBuf::from("cue.wav"),
        at: 1.0,
        output: PreviewOutput::Manual,
    }
}

#[test]
fn a_queued_scrub_is_not_idle() {
    // Keep the receiver off-thread so the request cannot be processed yet.
    let (worker, receiver, status) = queued_worker();
    assert!(worker.post(grain()));
    {
        let queued = lock(&status);
        assert_eq!(queued.grains, 0);
        assert!(!queued.is_idle(), "{queued:?}");
    }
    receiver.recv().unwrap();
    publish(
        &status,
        &[],
        Pass {
            asked: 1,
            ..Pass::default()
        },
    );
    let complete = lock(&status).clone();
    assert_eq!(complete.grains, 1);
    assert!(complete.is_idle(), "{complete:?}");
}

#[test]
fn a_failed_scrub_post_leaves_no_pending_work() {
    let (worker, receiver, status) = queued_worker();
    drop(receiver);
    assert!(!worker.post(grain()));
    let status = lock(&status);
    assert_eq!(status.grains, 0);
    assert!(status.is_idle(), "{status:?}");
}

#[test]
fn a_grain_that_has_not_sounded_yet_waits_for_its_stream() {
    let project = tempfile::tempdir().unwrap();
    let file = super::super::grain_workload::prepare(project.path());
    let mut sound = OpenSound::open(&file, PreviewOutput::Manual).unwrap();
    sound.play(4.5).unwrap();

    // Looked after before the stream has supplied a sample: it holds on.
    assert!(sound.advance());
    for _ in 0..10 {
        sound.render(480);
    }
    assert!(!sound.voice_ended(), "the grain let go before it sounded");
}

#[test]
fn a_grain_past_the_end_finishes_after_the_decoder_has_already_ended() {
    let project = tempfile::tempdir().unwrap();
    let file = super::super::grain_workload::prepare(project.path());
    let mut sound = OpenSound::open(&file, PreviewOutput::Manual).unwrap();
    sound.play(10.0).unwrap();

    acacia_benchmark_support::wait_until("decoder did not finish before the first render", None, || {
        let buffers = AudioState::of(&sound.app.world.resource::<Audio>()).stream_buffer_status();
        (buffers.active_decoders > 0).then_some(())
    });

    let output = sound.render(480);
    assert!(output.iter().all(|sample| *sample == 0.0));
    assert!(sound.voice_ended());
}

#[test]
fn a_late_scrub_tick_stays_inside_the_silent_prefix() {
    let project = tempfile::tempdir().unwrap();
    let file = super::super::grain_workload::prepare(project.path());
    let mut sound = OpenSound::open(&file, PreviewOutput::Manual).unwrap();
    sound.play(1.0).unwrap();

    let buffer_size = sound.app.world.resource::<AudioMixerSettings>().buffer_size as usize;
    sound.rendered_at -= Duration::from_secs(4);
    let mut rendered = Rendered::default();
    let running = sound.pump(&mut rendered);

    assert_eq!(rendered.peak, 0.0);
    assert_eq!(rendered.frames, buffer_size as u64);
    assert!(running);
}

#[test]
fn an_immediate_scrub_tick_renders_only_elapsed_frames() {
    let project = tempfile::tempdir().unwrap();
    let file = super::super::grain_workload::prepare(project.path());
    let mut sound = OpenSound::open(&file, PreviewOutput::Manual).unwrap();
    sound.play(1.0).unwrap();

    let buffer_size = sound.app.world.resource::<AudioMixerSettings>().buffer_size as usize;
    sound.rendered_at = Instant::now() + Duration::from_secs(60);
    let mut rendered = Rendered::default();
    let running = sound.pump(&mut rendered);

    assert!(running);
    assert!(rendered.frames < buffer_size as u64, "frames={}", rendered.frames);
    assert_eq!(rendered.frames, 0);
}

#[test]
fn a_stalled_manual_grain_still_sounds_and_plays_its_span() {
    let project = tempfile::tempdir().unwrap();
    let file = super::super::grain_workload::prepare(project.path());
    let mut sound = OpenSound::open(&file, PreviewOutput::Manual).unwrap();
    sound.play(4.5).unwrap();

    // Simulate a stall past STREAM_PATIENCE after a zero-frame tick.
    sound.rendered_at = Instant::now() + Duration::from_secs(60);
    sound.until = Instant::now() - Duration::from_secs(2);
    let mut rendered = Rendered::default();
    assert!(
        sound.pump(&mut rendered),
        "a stalled zero-frame tick must not drop the grain"
    );
    assert!(
        !sound.released,
        "a manual grain must not release before rendering any audio"
    );

    // Simulate a second stall past LINGER on another zero-frame tick.
    sound.rendered_at = Instant::now() + Duration::from_secs(60);
    sound.until = Instant::now() - Duration::from_secs(1);
    assert!(
        sound.pump(&mut rendered),
        "a second stalled zero-frame tick must not drop an unsounded grain"
    );

    // Advance one tick so the voice sounds, then stall past GRAIN wall time.
    sound.rendered_at = Instant::now() - TICK;
    assert!(sound.pump(&mut rendered));
    assert!(sound.sounded, "the grain should have sounded after rendering");
    sound.until = Instant::now() - Duration::from_secs(1);
    sound.rendered_at = Instant::now() - TICK;
    assert!(sound.pump(&mut rendered));
    assert!(
        !sound.released,
        "a wall-clock stall must not cut a manual grain before GRAIN frames are rendered"
    );

    // Finish the grain with normal manual ticks and verify it played its span and stops cleanly.
    let mut ticks = 0;
    loop {
        ticks += 1;
        assert!(ticks < 200, "manual grain did not finish");
        sound.rendered_at = Instant::now() - TICK;
        if !sound.pump(&mut rendered) {
            break;
        }
    }
    let rate = AudioState::of(&sound.app.world.resource::<Audio>())
        .clock_handle()
        .sample_rate();
    let buffer_size = sound.app.world.resource::<AudioMixerSettings>().buffer_size as u64;
    let expected_min_frames = duration_frames(GRAIN, rate);
    assert!(rendered.peak > 0.0, "the grain must have produced sound");
    assert!(
        rendered.frames >= expected_min_frames && rendered.frames <= expected_min_frames + 2 * buffer_size,
        "rendered {} frames, expected within {}..={}",
        rendered.frames,
        expected_min_frames,
        expected_min_frames + 2 * buffer_size
    );
    assert!(sound.voice_ended(), "the grain must let go when its span ends");
}

#[test]
fn manual_stage_limits_bound_waiting_sounding_and_linger_by_rendered_frames() {
    let project = tempfile::tempdir().unwrap();
    let file = super::super::grain_workload::prepare(project.path());
    let mut sound = OpenSound::open(&file, PreviewOutput::Manual).unwrap();
    sound.play(4.5).unwrap();
    let rate = AudioState::of(&sound.app.world.resource::<Audio>())
        .clock_handle()
        .sample_rate();

    let patience = duration_frames(STREAM_PATIENCE, rate);
    assert_eq!(patience, u64::from(rate));
    sound.stage_frames = patience - 1;
    assert!(!sound.stage_expired(Instant::now(), rate));
    sound.stage_frames = patience;
    assert!(sound.stage_expired(Instant::now(), rate));

    sound.sounded = true;
    let grain = duration_frames(GRAIN, rate);
    sound.stage_frames = grain - 1;
    assert!(!sound.stage_expired(Instant::now(), rate));
    sound.stage_frames = grain;
    assert!(sound.stage_expired(Instant::now(), rate));

    sound.released = true;
    let linger = duration_frames(LINGER, rate);
    sound.stage_frames = linger - 1;
    assert!(!sound.stage_expired(Instant::now(), rate));
    sound.stage_frames = linger;
    assert!(sound.stage_expired(Instant::now(), rate));
    assert!(!sound.advance(), "expired linger must stop the sound");
}

#[test]
fn reusing_an_open_sound_resets_its_render_clock() {
    let project = tempfile::tempdir().unwrap();
    let file = super::super::grain_workload::prepare(project.path());
    let mut sound = OpenSound::open(&file, PreviewOutput::Manual).unwrap();
    sound.play(1.0).unwrap();
    let buffer_size = sound.app.world.resource::<AudioMixerSettings>().buffer_size as usize;

    sound.rendered_at -= Duration::from_secs(4);
    sound.stage_frames = 5_000;
    sound.play(4.5).unwrap();
    assert_eq!(sound.stage_frames, 0);
    let mut rendered = Rendered::default();
    assert!(sound.pump(&mut rendered));
    assert!(
        rendered.frames < buffer_size as u64,
        "stale render clock caused an immediate catch-up burst of {} frames",
        rendered.frames
    );
}

#[test]
fn zero_frame_scrub_tick_preserves_render_clock() {
    let project = tempfile::tempdir().unwrap();
    let file = super::super::grain_workload::prepare(project.path());
    let mut sound = OpenSound::open(&file, PreviewOutput::Manual).unwrap();
    sound.play(1.0).unwrap();

    let future = Instant::now() + Duration::from_secs(60);
    sound.rendered_at = future;
    let mut rendered = Rendered::default();
    assert!(sound.pump(&mut rendered));
    assert_eq!(rendered.frames, 0);
    assert_eq!(sound.rendered_at, future);
}

#[test]
fn starting_a_grain_with_a_different_output_replaces_the_open_sound() {
    let project = tempfile::tempdir().unwrap();
    let file = super::super::grain_workload::prepare(project.path());
    let mut open = Vec::new();

    start(
        &mut open,
        &Grain {
            file: file.clone(),
            at: 1.0,
            output: PreviewOutput::Manual,
        },
    )
    .unwrap();
    assert_eq!(open.len(), 1);

    start(
        &mut open,
        &Grain {
            file: file.clone(),
            at: 4.5,
            output: PreviewOutput::Manual,
        },
    )
    .unwrap();
    assert_eq!(open.len(), 1, "same file and output must reuse the open sound");

    let result = start(
        &mut open,
        &Grain {
            file,
            at: 1.0,
            output: PreviewOutput::Unavailable,
        },
    );
    assert!(
        result.is_err(),
        "changing output mode to Unavailable must not silently reuse the Manual engine"
    );
    assert!(
        open.is_empty(),
        "a failed output switch must not leave the old engine open"
    );
}
