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
