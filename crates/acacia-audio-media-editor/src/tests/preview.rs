//! The preview engine's lifetime, through the thread the provider talks to.
//! Everything runs with no device; `PreviewOutput::Unavailable` is the host
//! that has none.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::engine::{Command, Open, PreviewWorker, Report, Subject};
use super::{Audition, AuditionStatus, PreviewCounters, SharedCounters, Transport};
use acacia_audio_session_editor::output::PreviewOutput;

pub(super) const PATIENCE: Duration = Duration::from_secs(20);
/// Long enough to still be playing whenever a test looks.
pub(super) const LONG: u32 = 48_000 * 60;
/// Over within a frame or two.
const SHORT: u32 = 64;
/// What the panel says of a clip that is ready.
const READY: &str = "Play it from the Clip Audition window.";

pub(crate) fn wav(frames: u32) -> Vec<u8> {
    let data = frames * 2;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&48_000u32.to_le_bytes());
    bytes.extend_from_slice(&96_000u32.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    bytes.resize(bytes.len() + data as usize, 0);
    bytes
}

pub(super) struct Preview {
    project: tempfile::TempDir,
    worker: Option<PreviewWorker>,
    counters: Arc<SharedCounters>,
    playing: Arc<AtomicBool>,
    next: u64,
}

impl Preview {
    pub(super) fn new() -> Self {
        let project = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(project.path().join("assets")).unwrap();
        let counters = Arc::new(SharedCounters::default());
        let playing = Arc::new(AtomicBool::new(false));
        let worker = PreviewWorker::spawn(counters.clone(), playing.clone()).unwrap();
        let preview = Self {
            project,
            worker: Some(worker),
            counters,
            playing,
            next: 0,
        };
        preview.write("assets/long.wav", &wav(LONG));
        preview.write("assets/other.wav", &wav(LONG));
        preview.write("assets/short.wav", &wav(SHORT));
        preview
    }

    pub(super) fn write(&self, path: &str, bytes: &[u8]) {
        std::fs::write(self.project.path().join(path), bytes).unwrap();
    }

    fn worker(&self) -> &PreviewWorker {
        self.worker.as_ref().unwrap()
    }

    pub(super) fn counters(&self) -> PreviewCounters {
        self.counters.read()
    }

    fn open(&mut self, path: &str, subject: Subject, output: PreviewOutput) -> u64 {
        self.next += 1;
        assert!(self.worker().send(Command::Open(Open {
            request: self.next,
            project: self.project.path().to_owned(),
            path: path.to_owned(),
            subject,
            output,
        })));
        self.next
    }

    pub(super) fn clip(&mut self, path: &str) -> u64 {
        self.open(path, Subject::Clip, PreviewOutput::Manual)
    }

    fn report(&self) -> Report {
        self.worker().wait_report(PATIENCE)
    }

    /// The panel text the next report brings.
    pub(super) fn ready(&self) -> (u64, String, String) {
        match self.report() {
            Report::Ready {
                request,
                detail,
                message,
            } => (request, detail, message),
            other => panic!("Expected a ready preview, got {other:?}"),
        }
    }

    fn failure(&self) -> (u64, String) {
        match self.report() {
            Report::Failed { request, error } => (request, error),
            other => panic!("Expected a failure, got {other:?}"),
        }
    }

    pub(super) fn settle(&self, what: &str, done: impl Fn(&PreviewCounters) -> bool) {
        self.settle_before(what, done, Instant::now() + PATIENCE);
    }

    fn settle_before(&self, what: &str, done: impl Fn(&PreviewCounters) -> bool, deadline: Instant) {
        assert!(
            self.counters.wait_until(deadline, || done(&self.counters())),
            "Never saw {what}: {:?}",
            self.counters()
        );
    }

    pub(super) fn settle_idle(&self) {
        self.settle("the preview idle", PreviewCounters::is_idle);
    }

    pub(super) fn ask(&self, action: Audition) {
        assert!(self.worker().send(Command::Audition(action)));
    }

    pub(super) fn play(&self) {
        self.ask(Audition::Play);
    }

    pub(super) fn barrier(&self) {
        self.barrier_before(Instant::now() + PATIENCE);
    }

    fn barrier_before(&self, deadline: Instant) {
        let (done, received) = std::sync::mpsc::channel();
        assert!(self.worker().send(Command::Barrier(done)));
        received
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("preview did not finish the queued commands");
    }

    pub(super) fn status(&self) -> AuditionStatus {
        self.counters.status()
    }

    pub(super) fn settle_status(&self, what: &str, done: impl Fn(&AuditionStatus) -> bool) -> AuditionStatus {
        let mut answer = None;
        assert!(
            self.counters.wait_until(Instant::now() + PATIENCE, || {
                let status = self.status();
                if done(&status) {
                    answer = Some(status);
                    true
                } else {
                    false
                }
            }),
            "Never saw {what}: {:?} holding {:?}",
            self.status(),
            self.counters()
        );
        answer.unwrap()
    }

    pub(super) fn settle_playing(&self) {
        let deadline = Instant::now() + PATIENCE;
        self.barrier_before(deadline);
        self.settle_before(
            "a voice playing",
            |counters| counters.engines == 1 && counters.voices == 1 && counters.loaded_clips == 1,
            deadline,
        );
    }
}

#[test]
fn repeated_previews_and_switches_return_to_the_baseline() {
    let mut preview = Preview::new();
    assert_eq!(preview.counters().auditions, 0, "Starting the thread plays nothing");
    for round in 0..8u64 {
        let path = if round % 2 == 0 {
            "assets/long.wav"
        } else {
            "assets/other.wav"
        };
        let request = preview.clip(path);
        let (answered, detail, message) = preview.ready();
        assert_eq!(answered, request);
        assert_eq!(detail, "60.00 s, 48000 Hz, 1 channel");
        assert_eq!(message, READY);
        preview.play();
        preview.settle_playing();
        assert_eq!(preview.counters().auditions, round + 1);

        assert!(preview.worker().send(Command::Release(request)));
        preview.settle_idle();
    }
    let counters = preview.counters();
    assert_eq!(counters.workers, 1);
    assert_eq!(counters.auditions, 8);

    // The editor releases before it opens, but a selection racing past an
    // unanswered preview still leaves one engine.
    preview.clip("assets/long.wav");
    preview.clip("assets/other.wav");
    preview.ready();
    preview.ready();
    preview.play();
    preview.settle_playing();
    assert!(preview.worker().send(Command::Release(preview.next)));
    preview.settle_idle();
    assert_eq!(preview.status(), AuditionStatus::default());
}

#[test]
fn a_clip_that_has_played_out_lets_go_without_a_release() {
    let mut preview = Preview::new();
    let request = preview.clip("assets/short.wav");
    assert_eq!(preview.ready().0, request);
    preview.play();
    preview.settle("the voice started", |counters| counters.auditions == 1);
    preview.settle_idle();
    let over = preview.settle_status("the clip back at its start", |status| {
        status.transport == Transport::Stopped && status.position == 0.0
    });
    assert!(over.clip.is_some(), "The clip stays open to play again");
    preview.play();
    preview.settle("the voice started again", |counters| counters.auditions == 2);
    preview.settle_idle();
    assert!(
        preview.worker().send(Command::Release(request)),
        "A release finds nothing to do"
    );
    assert!(preview.worker().send(Command::Release(request)));
    assert!(preview.worker().send(Command::Release(9_999)));
    preview.clip("assets/long.wav");
    preview.ready();
    preview.play();
    preview.settle_playing();
}

#[test]
fn a_host_with_no_device_shows_why_and_holds_nothing() {
    let mut preview = Preview::new();
    let request = preview.open("assets/long.wav", Subject::Clip, PreviewOutput::Unavailable);
    let (answered, detail, message) = preview.ready();
    assert_eq!(answered, request);
    assert_eq!(
        detail, "60.00 s, 48000 Hz, 1 channel",
        "The clip still describes itself"
    );
    assert_eq!(message, READY);
    preview.play();
    let status = preview.settle_status("the reason", |status| !status.message.is_empty());
    assert!(status.message.starts_with("No sound: "), "{status:?}");
    assert!(status.message.len() > "No sound: ".len(), "{status:?}");
    assert_eq!(status.transport, Transport::Stopped);
    preview.settle_idle();
    assert_eq!(preview.counters().auditions, 0);

    preview.clip("assets/long.wav");
    preview.ready();
    preview.play();
    preview.settle_playing();
}

#[test]
fn a_clip_that_will_not_load_fails_and_the_next_one_plays() {
    let mut preview = Preview::new();
    preview.write("assets/broken.wav", b"not a sound file");
    preview.write("assets/notes.txt", b"not a sound file either");

    for (path, expected) in [
        ("assets/broken.wav", "broken.wav"),
        ("assets/gone.wav", "gone.wav"),
        ("assets/notes.txt", "'.txt'"),
    ] {
        let request = preview.clip(path);
        let (answered, error) = preview.failure();
        assert_eq!(answered, request);
        assert!(error.contains(expected), "{error}");
        preview.settle_idle();
    }
    assert_eq!(preview.counters().auditions, 0);
    assert_eq!(preview.status(), AuditionStatus::default());

    preview.clip("assets/long.wav");
    preview.ready();
    preview.play();
    preview.settle_playing();
}

#[test]
fn the_game_takes_the_output_and_previews_wait_for_it() {
    let mut preview = Preview::new();
    preview.clip("assets/long.wav");
    preview.ready();
    preview.play();
    preview.settle_playing();

    preview.playing.store(true, Ordering::Release);
    preview.settle_idle();

    // The clip it held stays open, and Play says why it has to wait.
    preview.play();
    let waiting = preview.settle_status("the wait explained", |status| {
        status.message.contains("while the game plays")
    });
    assert_eq!(waiting.transport, Transport::Stopped);
    assert_eq!(preview.counters().auditions, 1);

    let during = preview.clip("assets/other.wav");
    let (answered, detail, message) = preview.ready();
    assert_eq!(answered, during);
    assert_eq!(detail, "");
    assert!(message.contains("while the game plays"), "{message}");
    preview.settle_idle();
    assert_eq!(preview.counters().auditions, 1);

    preview.playing.store(false, Ordering::Release);
    preview.clip("assets/other.wav");
    preview.ready();
    preview.play();
    preview.settle_playing();
}

fn event(instrument: &str) -> Vec<u8> {
    format!(
        "type = \"acacia.audio.audioevent\"\nname = \"step\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"oldest\"\n\n{instrument}\n"
    )
    .into_bytes()
}

#[test]
fn an_event_auditions_the_clip_it_names() {
    let mut preview = Preview::new();
    let event_open =
        |preview: &mut Preview| preview.open("assets/step.acaciadata", Subject::Event, PreviewOutput::Manual);

    preview.write(
        "assets/step.acaciadata",
        &event("[instrument]\ntype = \"single\"\nclip = \"project://assets/long.wav#cue\"\n"),
    );
    let request = event_open(&mut preview);
    let (answered, detail, message) = preview.ready();
    assert_eq!(answered, request);
    assert_eq!(detail, "60.00 s, 48000 Hz, 1 channel");
    assert_eq!(message, "assets/long.wav: play it from the Clip Audition window.");
    assert_eq!(preview.status().clip.unwrap().path, "assets/long.wav");
    preview.play();
    preview.settle_playing();
    assert!(preview.worker().send(Command::Release(request)));
    preview.settle_idle();

    preview.write(
        "assets/step.acaciadata",
        &event("[instrument]\ntype = \"multi\"\nclips = [\"project://assets/long.wav\", \"project://assets/other.wav\"]\nselection = \"random\"\n"),
    );
    event_open(&mut preview);
    let (_, _, message) = preview.ready();
    assert_eq!(
        message,
        "assets/long.wav, the first of 2 clips: play it from the Clip Audition window."
    );

    preview.write(
        "assets/step.acaciadata",
        &event("[instrument]\ntype = \"programmer\"\nname = \"step\"\n"),
    );
    event_open(&mut preview);
    let (_, detail, message) = preview.ready();
    assert_eq!(detail, "step");
    assert!(message.contains("nothing to audition"), "{message}");
    preview.settle_idle();

    preview.write(
        "assets/step.acaciadata",
        &event("[instrument]\ntype = \"single\"\nclip = \"pkg://elsewhere/step.wav\"\n"),
    );
    event_open(&mut preview);
    let (_, detail, message) = preview.ready();
    assert_eq!(detail, "step");
    assert!(message.contains("pkg://elsewhere/step.wav"), "{message}");
    preview.settle_idle();

    preview.write("assets/step.acaciadata", b"not = [ a document");
    event_open(&mut preview);
    let (_, error) = preview.failure();
    assert!(error.contains("assets/step.acaciadata"), "{error}");
    preview.settle_idle();
}

#[test]
fn an_event_naming_its_clip_by_id_asks_where_it_is() {
    let mut preview = Preview::new();
    preview.write(
        "assets/step.acaciadata",
        &event("[instrument]\ntype = \"single\"\nclip = \"the-id\"\n"),
    );
    let open = |preview: &mut Preview| {
        let request = preview.open("assets/step.acaciadata", Subject::Event, PreviewOutput::Manual);
        assert_eq!(
            preview.report(),
            Report::Resolve {
                request,
                reference: "the-id".to_owned(),
            }
        );
        request
    };

    let request = open(&mut preview);
    assert!(preview.worker().send(Command::Resolved {
        request,
        path: Ok("assets/long.wav".to_owned()),
    }));
    let (answered, _, message) = preview.ready();
    assert_eq!(answered, request);
    assert_eq!(message, "assets/long.wav: play it from the Clip Audition window.");
    preview.play();
    preview.settle_playing();
    assert!(preview.worker().send(Command::Release(request)));
    preview.settle_idle();

    let request = open(&mut preview);
    assert!(preview.worker().send(Command::Resolved {
        request,
        path: Err("Reference 'the-id' names no asset.".to_owned()),
    }));
    assert_eq!(preview.failure().1, "Reference 'the-id' names no asset.");

    // A preview released while it waited does not start when the answer comes.
    let request = open(&mut preview);
    assert!(preview.worker().send(Command::Release(request)));
    assert!(preview.worker().send(Command::Resolved {
        request,
        path: Ok("assets/long.wav".to_owned()),
    }));
    preview.clip("assets/short.wav");
    assert_eq!(preview.ready().0, preview.next);
    assert_eq!(
        preview.status().clip.unwrap().path,
        "assets/short.wav",
        "The released preview never opened"
    );
    assert_eq!(preview.counters().auditions, 1);
}

#[test]
fn stopping_the_session_lets_go_of_everything() {
    let mut preview = Preview::new();
    preview.clip("assets/long.wav");
    preview.ready();
    preview.play();
    preview.settle_playing();
    drop(preview.worker.take());
    assert_eq!(
        preview.counters(),
        PreviewCounters {
            auditions: 1,
            ..PreviewCounters::default()
        }
    );
    assert_eq!(preview.status(), AuditionStatus::default());
}

#[test]
fn a_thread_that_dies_says_so_and_holds_nothing() {
    let mut preview = Preview::new();
    preview.clip("assets/long.wav");
    preview.ready();
    preview.play();
    preview.settle_playing();
    assert!(preview.worker().send(Command::Panic));
    preview.worker().wait_stopped(PATIENCE);
    preview.settle("the thread gone", |counters| counters.workers == 0);
    preview.settle_idle();
    assert_eq!(preview.status(), AuditionStatus::default());
    assert!(
        !preview.worker().send(Command::Release(1)),
        "A dead thread refuses, so the provider knows to start another"
    );
}

#[test]
fn play_while_waiting_or_released_explains_why() {
    let mut preview = Preview::new();
    preview.write(
        "assets/step.acaciadata",
        &event("[instrument]\ntype = \"single\"\nclip = \"the-id\"\n"),
    );

    let request = preview.open("assets/step.acaciadata", Subject::Event, PreviewOutput::Manual);
    assert_eq!(
        preview.report(),
        Report::Resolve {
            request,
            reference: "the-id".to_owned(),
        }
    );
    preview.play();
    preview.barrier();
    let waiting = preview.status();
    assert!(waiting.clip.is_none(), "{waiting:?}");
    assert_eq!(waiting.transport, Transport::Stopped);
    assert!(!waiting.message.is_empty(), "Play while resolving must say why");
    assert_eq!(preview.counters().auditions, 0);

    assert!(preview.worker().send(Command::Resolved {
        request,
        path: Ok("assets/long.wav".to_owned()),
    }));
    preview.ready();
    let ready = preview.status();
    assert!(ready.clip.is_some(), "{ready:?}");
    assert_eq!(ready.message, "", "Selecting clears any prior notice");

    assert!(preview.worker().send(Command::Release(request)));
    preview.play();
    preview.barrier();
    let released = preview.status();
    assert!(released.clip.is_none(), "{released:?}");
    assert_eq!(released.transport, Transport::Stopped);
    assert!(!released.message.is_empty(), "Play after release must say why");
    assert_eq!(preview.counters().auditions, 0);

    preview.write("assets/broken.wav", b"not a sound file");
    preview.clip("assets/broken.wav");
    preview.failure();
    assert_eq!(preview.status(), AuditionStatus::default());
    preview.play();
    preview.barrier();
    let failed = preview.status();
    assert!(failed.clip.is_none(), "{failed:?}");
    assert!(
        failed.message.contains("broken.wav"),
        "Play after open failure must surface why: {failed:?}"
    );
}

#[test]
fn play_just_as_a_finished_engine_awaits_cleanup_starts_a_new_voice() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(project.path().join("assets")).unwrap();
    std::fs::write(project.path().join("assets/short.wav"), wav(SHORT)).unwrap();
    let counters = Arc::new(SharedCounters::default());
    let playing = Arc::new(AtomicBool::new(false));
    let (report_tx, _reports) = std::sync::mpsc::channel();
    let mut auditions = super::engine::Auditions::new(report_tx, counters.clone(), playing);

    auditions.handle(Command::Open(Open {
        request: 1,
        project: project.path().to_owned(),
        path: "assets/short.wav".to_owned(),
        subject: Subject::Clip,
        output: PreviewOutput::Manual,
    }));
    auditions.handle(Command::Audition(Audition::Play));
    assert_eq!(counters.read().auditions, 1);

    // Finish the short clip directly before look_after() runs so self.engine
    // still holds a stopped voice when the next Play arrives.
    let engine = auditions.engine.as_mut().unwrap();
    let deadline = Instant::now() + PATIENCE;
    while engine.transport() != Transport::Stopped {
        assert!(Instant::now() < deadline, "short voice did not finish");
        let _ = engine.render(512);
    }

    auditions.handle(Command::Audition(Audition::Play));
    auditions.look_after();
    assert_eq!(counters.read().auditions, 2);
    assert_eq!(auditions.status().transport, Transport::Playing);
}

#[test]
fn releasing_only_clears_a_matching_unopened_reason() {
    let mut preview = Preview::new();
    preview.write("assets/broken.wav", b"not a sound file");

    let first = preview.clip("assets/long.wav");
    preview.ready();
    let failed = preview.clip("assets/broken.wav");
    preview.failure();

    assert!(preview.worker().send(Command::Release(first)));
    preview.play();
    preview.barrier();
    let kept = preview.status();
    assert!(kept.clip.is_none(), "{kept:?}");
    assert!(
        kept.message.contains("broken.wav"),
        "releasing another request keeps the failure reason: {kept:?}"
    );

    assert!(preview.worker().send(Command::Release(failed)));
    preview.play();
    preview.barrier();
    let cleared = preview.status();
    assert!(cleared.clip.is_none(), "{cleared:?}");
    assert_eq!(cleared.message, crate::preview::NO_CLIP);
}
