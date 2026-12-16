use std::sync::mpsc;

use acacia_audio::AudioMixerSettings;

use super::*;

const PATIENCE: Duration = Duration::from_secs(20);

/// Audio with no render behind it: what it is sent stays queued.
fn unrendered() -> (AudioState, crossbeam_channel::Receiver<acacia_audio::AudioCommand>) {
    let (commands, queue) = crossbeam_channel::bounded(16);
    (AudioState::new(commands, &AudioMixerSettings::default()), queue)
}

fn logs(directory: &Path) -> usize {
    std::fs::read_dir(directory).map_or(0, |entries| entries.count())
}

#[test]
fn a_capture_lets_go_of_the_writers_that_have_finished() {
    let (audio, _queue) = unrendered();
    let directory = tempfile::tempdir().unwrap();
    let mut captures = PlayCaptures::new(directory.path().to_owned());
    captures.start(&audio).unwrap();
    captures.stop().unwrap();
    acacia_benchmark_support::wait_until("the log was written", Some(PATIENCE), || {
        captures.writers[0].is_finished().then_some(())
    });
    assert_eq!(logs(directory.path()), 1);

    captures.start(&audio).unwrap();
    assert!(captures.writers.is_empty(), "The finished writer is still held");
    captures.stop().unwrap();
    drop(captures);
    assert_eq!(logs(directory.path()), 2);
}

#[test]
fn a_capture_the_render_never_answers_closes_after_its_settle_time() {
    let (mut audio, _queue) = unrendered();
    let capture = audio.capture_commands(AudioCommandCaptureOptions::default()).unwrap();
    audio.set_master_volume(0.5).unwrap();
    capture.stop();
    assert!(capture.snapshot().status.queued > 0, "The edit waits on a render");

    let (closed, log) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = closed.send(settled_log(&capture));
    });
    let log = log
        .recv_timeout(PATIENCE)
        .expect("A capture the render never answers waits forever");
    assert!(log.status.queued > 0, "The log says what never answered");
}
