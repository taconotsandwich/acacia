//! Recordings against a real game over a real socket: what it captures replays
//! to what it played, what cannot replay says why, and looks are never exact.

use std::path::Path;
use std::time::{Duration, Instant};

use acacia_audio::{
    AudioCommandCaptureLog, AudioCommandCaptureOptions, AudioInspection, AudioLiveEditResult, RecordedAudioCommand,
};

use super::replay::{compare, pass_of, problems};
use super::*;
use crate::live::views::testing::{Game, RATE, Scripted, inspection, observation};
use acacia_audio_session_editor::live::{LiveClient, LiveCommandState, LiveStatus};

const PATIENCE: Duration = Duration::from_secs(60);

fn accepted() -> LiveCommandState {
    LiveCommandState::Accepted {
        result: AudioLiveEditResult::Accepted,
    }
}

fn live() -> Option<LiveStatus> {
    Some(LiveStatus::Connected { runtime: 1 })
}

fn is_done(reading: Option<&Reading>) -> bool {
    !matches!(reading, None | Some(Reading::Opening | Reading::Replaying { .. }))
}

/// Read an opened recording to its end, with no game to run.
fn settled(view: &mut RecordingView<u64>, project: &Path) -> Reading {
    let link = Scripted::default();

    acacia_benchmark_support::wait_until("recording view did not finish reading", Some(PATIENCE), || {
        if is_done(view.reading()) {
            return Some(());
        }

        view.update(&link, Some(project), Instant::now());

        None
    });
    view.reading().unwrap().clone()
}

fn write_log(project: &Path, name: &str, log: &AudioCommandCaptureLog) {
    let directory = captures_dir(project);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join(name), serde_json::to_vec(log).unwrap()).unwrap();
}

fn opened(project: &Path, name: &str) -> (RecordingView<u64>, Reading) {
    let mut view = RecordingView::default();
    view.file_field = name.to_owned();
    view.open_named(Some(project));
    let reading = settled(&mut view, project);
    (view, reading)
}

/// What a game's capture holds after a tone before it and a tone during it.
fn real_log(options: AudioCommandCaptureOptions) -> AudioCommandCaptureLog {
    let mut game = Game::start();
    game.tone(500.0, 0.25);
    game.frame();
    let capture = game.state.capture_commands(options).unwrap();
    game.tone(1000.0, 0.25);
    game.tone(1500.0, 0.25);
    game.frame();
    game.frame();
    capture.stop();
    capture.snapshot()
}

/// Capture a game from the view: start, a tone, stop, and on to the verdict.
fn capture_through_the_view(game: &mut Game, client: &mut LiveClient, view: &mut RecordingView, project: &Path) {
    game.drive(client, "a first look", |client| client.observation().is_some());
    view.start_capture(client, Some(project));
    game.drive(client, "the capture to start", |client| {
        view.update(&*client, Some(project), Instant::now());
        view.text(Instant::now()).status.contains("Capturing")
    });
    game.tone(1500.0, 0.25);
    game.frame();
    game.frame();
    view.stop_capture(client);
    game.drive(client, "a verdict", |client| {
        view.update(&*client, Some(project), Instant::now());
        is_done(view.reading())
    });
}

#[test]
fn a_whole_capture_replays_what_the_game_played() {
    let project = tempfile::tempdir().unwrap();
    let mut game = Game::start();
    game.keep_captures(project.path(), AudioCommandCaptureOptions::default());
    game.tone(1000.0, 0.25);
    let mut client = game.client();
    let mut view = RecordingView::default();

    capture_through_the_view(&mut game, &mut client, &mut view, project.path());

    let text = view.text(Instant::now());
    let Some(Reading::Exact { pass, .. }) = view.reading() else {
        panic!("{}", text.verdict);
    };
    let played = game.captured_sound();
    assert!(!played.is_empty());
    assert_eq!(*pass, pass_of(played, 2, RATE as u32));
    assert!(pass.peak > 0.2, "{pass:?}");
    assert!(text.verdict.contains(": exact replay."), "{}", text.verdict);
    assert!(text.detail.contains("Commands: 1 accepted"), "{}", text.detail);
    assert!(!text.status.contains("Capturing"), "{}", text.status);
}

#[test]
fn opening_the_newest_capture_proves_it_again() {
    let project = tempfile::tempdir().unwrap();
    let mut game = Game::start();
    game.keep_captures(project.path(), AudioCommandCaptureOptions::default());
    game.tone(1000.0, 0.25);
    let mut client = game.client();
    let mut first = RecordingView::default();
    capture_through_the_view(&mut game, &mut client, &mut first, project.path());
    let expected = first.reading().unwrap().clone();

    let mut view = RecordingView::default();
    view.open_newest(Some(project.path()));
    assert_eq!(settled(&mut view, project.path()), expected);
}

#[test]
fn a_capture_that_dropped_commands_is_flagged_and_never_replayed() {
    let project = tempfile::tempdir().unwrap();
    let mut game = Game::start();
    game.keep_captures(
        project.path(),
        AudioCommandCaptureOptions {
            max_commands: 1,
            ..Default::default()
        },
    );
    game.tone(1000.0, 0.25);
    let mut client = game.client();
    let mut view = RecordingView::default();
    game.drive(&mut client, "a first look", |client| client.observation().is_some());
    view.start_capture(&mut client, Some(project.path()));
    game.drive(&mut client, "the capture to start", |client| {
        view.update(&*client, Some(project.path()), Instant::now());
        view.text(Instant::now()).status.contains("Capturing")
    });
    game.tone(1500.0, 0.25);
    game.tone(2000.0, 0.25);
    game.tone(2500.0, 0.25);
    game.frame();
    view.stop_capture(&mut client);
    game.drive(&mut client, "a verdict", |client| {
        view.update(&*client, Some(project.path()), Instant::now());
        is_done(view.reading())
    });

    assert!(
        matches!(view.reading(), Some(Reading::Incomplete { .. })),
        "{:?}",
        view.reading()
    );
    let verdict = view.text(Instant::now()).verdict;
    assert!(verdict.contains("incomplete"), "{verdict}");
    assert!(verdict.contains("Commands dropped: 2."), "{verdict}");
    assert!(!verdict.contains(": exact replay."), "{verdict}");
}

#[test]
fn a_capture_saved_while_recording_is_flagged() {
    let project = tempfile::tempdir().unwrap();
    let mut game = Game::start();
    game.tone(1000.0, 0.25);
    let capture = game
        .state
        .capture_commands(AudioCommandCaptureOptions::default())
        .unwrap();
    game.frame();
    write_log(project.path(), "play-1.json", &capture.snapshot());
    drop(capture);

    let (view, reading) = opened(project.path(), "play-1.json");
    assert!(matches!(reading, Reading::Incomplete { .. }), "{reading:?}");
    let verdict = view.text(Instant::now()).verdict;
    assert!(verdict.contains("It was still recording"), "{verdict}");
}

#[test]
fn a_command_with_no_recipe_is_named() {
    let project = tempfile::tempdir().unwrap();
    let mut log = real_log(AudioCommandCaptureOptions::default());
    log.commands[0].command = RecordedAudioCommand::Unavailable {
        command: "a_processor_this_lacks".into(),
    };
    write_log(project.path(), "play-1.json", &log);

    let (view, reading) = opened(project.path(), "play-1.json");
    assert!(matches!(reading, Reading::Incomplete { .. }), "{reading:?}");
    let verdict = view.text(Instant::now()).verdict;
    assert!(verdict.contains(": 1 (a_processor_this_lacks)."), "{verdict}");
}

/// A way to spoil a whole log, and the line it must bring.
type Lack = (fn(&mut AudioCommandCaptureLog), &'static str);

#[test]
fn every_lack_a_capture_can_report_has_its_line() {
    let whole = real_log(AudioCommandCaptureOptions::default());
    assert_eq!(problems(&whole), Vec::<String>::new());
    let lacks: [Lack; 9] = [
        (
            |log| log.status.recording = true,
            "It was still recording when it was saved.",
        ),
        (
            |log| log.status.checkpoint = acacia_audio::AudioCheckpointStatus::Pending,
            "It has no whole starting state: Pending.",
        ),
        (
            |log| log.status.runtime_changed = true,
            "The game's audio restarted during it.",
        ),
        (|log| log.status.missed_commands = 3, "Commands dropped: 3."),
        (|log| log.status.missed_graph_inputs = 3, "Graph inputs dropped: 3."),
        (
            |log| log.status.missed_input_observations = 3,
            "Input dropped: 3 observations.",
        ),
        (|log| log.status.missed_render_blocks = 3, "Render blocks dropped: 3."),
        (
            |log| log.status.queued = 3,
            "Commands that never reached the render: 3.",
        ),
        (
            |log| log.status.pending_render_blocks = 3,
            "The game stopped before it had reported all of it.",
        ),
    ];
    for (lack, line) in lacks {
        let mut log = whole.clone();
        lack(&mut log);
        assert_eq!(problems(&log), [line]);
    }
}

#[test]
fn replays_that_differ_are_not_exact() {
    let first = pass_of(&[0.5, 0.25], 2, RATE as u32);
    let second = pass_of(&[0.5, f32::from_bits(0.25f32.to_bits() + 1)], 2, RATE as u32);
    assert_ne!(first.fingerprint, second.fingerprint);
    let reading = compare(String::new(), first, second);
    assert!(matches!(reading, Reading::Differs { .. }), "{reading:?}");
    assert!(matches!(compare(String::new(), first, first), Reading::Exact { .. }));
}

#[test]
fn the_verdict_says_exact_only_of_what_was_proven() {
    let pass = pass_of(&[0.5, 0.5], 2, RATE as u32);
    let about = String::new();
    let exact = Reading::Exact {
        about: about.clone(),
        pass,
    };
    assert!(show::verdict_text("a", &exact).starts_with("a: exact replay."));
    for reading in [
        Reading::Opening,
        Reading::Failed("no".to_owned()),
        Reading::Looks(LooksFile::default()),
        Reading::Incomplete {
            about: about.clone(),
            problems: vec!["no".to_owned()],
        },
        Reading::Replaying {
            about: about.clone(),
            pass: 1,
            seconds: 0.0,
            total_seconds: 1.0,
        },
        Reading::Differs {
            about: about.clone(),
            first: pass,
            second: pass,
        },
        Reading::ReplayFailed {
            about: about.clone(),
            seconds: 0.5,
            error: "no".to_owned(),
        },
    ] {
        let verdict = show::verdict_text("a", &reading);
        assert!(!verdict.starts_with("a: exact replay."), "{verdict}");
    }
}

#[test]
fn an_exact_verdict_says_how_long_came_out_the_same() {
    let pass = Pass {
        frames: 96_000,
        sample_rate: 48_000,
        peak: 0.5,
        rms: 0.25,
        fingerprint: 0,
    };
    let exact = |pass| Reading::Exact {
        about: String::new(),
        pass,
    };
    assert_eq!(
        show::verdict_text("a", &exact(pass)),
        "a: exact replay. 2.00 s came out the same twice, sample for sample. Peak -6.0 dB, RMS -12.0 dB"
    );
    // A pass that names no rate is not divided by zero.
    let rateless = Pass { sample_rate: 0, ..pass };
    assert!(show::verdict_text("a", &exact(rateless)).contains(" 96000.00 s came out"));
}

#[test]
fn saved_looks_preserve_the_recorded_float_values() {
    let project = tempfile::tempdir().unwrap();
    let recorded = LooksFile {
        looks: vec![ProfileLook {
            seconds: 1.9954998,
            render_avg_percent: 155.1109,
            render_max_percent: 413.4025,
            master_peak: 0.17677669,
            ..Default::default()
        }],
        ..Default::default()
    };
    let path = file::write_looks(project.path(), &recorded).unwrap();
    let file::Recording::Looks(reopened) = file::read(&path).unwrap() else {
        panic!("saved looks reopened as commands");
    };
    assert_eq!(reopened, recorded);
}

#[test]
fn looks_at_a_game_are_never_called_exact() {
    let project = tempfile::tempdir().unwrap();
    let mut game = Game::start();
    game.keep_captures(project.path(), AudioCommandCaptureOptions::default());
    game.tone(1000.0, 0.25);
    let mut client = game.client();
    let mut view = RecordingView::default();
    view.start_looks(Instant::now());
    game.drive(&mut client, "some looks", |client| {
        view.update(&*client, Some(project.path()), Instant::now());
        view.text(Instant::now()).status.contains("Taking looks: 5 ")
    });
    view.stop_looks(Some(project.path()));

    let saved = std::fs::read_dir(captures_dir(project.path()))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .file_name()
        .into_string()
        .unwrap();
    assert!(saved.starts_with("looks-"), "{saved}");
    let Some(Reading::Looks(file)) = view.reading() else {
        panic!("{:?}", view.reading());
    };
    let file = file.clone();
    assert!(file.looks.iter().all(|look| look.voices == 1));
    let text = view.text(Instant::now());
    assert!(
        text.verdict.contains("observation only, not an exact replay"),
        "{}",
        text.verdict
    );
    assert!(text.detail.contains(" looks over "), "{}", text.detail);

    // Nor do they become one by being saved and opened again, nor are they taken
    // for the newest capture.
    let (reopened, reading) = opened(project.path(), &saved);
    assert_eq!(reading, Reading::Looks(file));
    assert_eq!(reopened.text(Instant::now()).verdict, text.verdict);
    let mut newest: RecordingView = RecordingView::default();
    newest.open_newest(Some(project.path()));
    assert!(newest.reading().is_none());
    assert!(newest.text(Instant::now()).status.contains("holds no captures yet"));
}

#[test]
fn looks_count_what_they_missed_and_end_at_the_most_they_hold() {
    let project = tempfile::tempdir().unwrap();
    let snapshot: AudioInspection = inspection();
    let now = Instant::now();
    let mut link = Scripted {
        status: live(),
        ..Default::default()
    };
    let mut view = RecordingView::default();
    view.start_looks(now);
    let mut see = |view: &mut RecordingView<u64>, sequence: u64, runtime: u64| {
        link.observation = Some(observation(sequence, runtime, snapshot.clone()));
        view.update(&link, Some(project.path()), now);
    };
    see(&mut view, 1, 1);
    see(&mut view, 1, 1);
    see(&mut view, 4, 1);
    see(&mut view, 1, 2);
    assert!(view.text(now).status.contains("Taking looks: 3 "));
    for sequence in 2..MAX_LOOKS as u64 {
        see(&mut view, sequence, 2);
    }
    let Some(Reading::Looks(file)) = view.reading() else {
        panic!("{:?}", view.text(now));
    };
    assert_eq!(file.looks.len(), MAX_LOOKS);
    assert_eq!(file.missed, 2);
    assert_eq!(file.restarts, 1);
    assert!(file.cut_short);
    let detail = view.text(now).detail;
    assert!(detail.contains("Looks missed: 2."), "{detail}");
    assert!(detail.contains("restarted 1 times"), "{detail}");
    assert!(detail.contains("the most it can hold"), "{detail}");
    assert!(detail.matches("\nAt ").count() <= MAX_ROWS, "{detail}");
    assert_eq!(std::fs::read_dir(captures_dir(project.path())).unwrap().count(), 1);
}

#[test]
fn a_game_that_will_not_capture_is_said_to() {
    let project = tempfile::tempdir().unwrap();
    let now = Instant::now();
    let mut view = RecordingView::default();
    let mut link = Scripted::default();

    view.start_capture(&mut link, Some(project.path()));
    assert!(view.text(now).status.contains("enter Play first"));
    assert!(link.sent.is_empty());

    link.status = live();
    view.start_capture(&mut link, None);
    assert!(view.text(now).status.contains("needs a project"));
    assert!(link.sent.is_empty());

    view.start_capture(&mut link, Some(project.path()));
    assert_eq!(link.operations(), ["start_capture"]);
    view.start_capture(&mut link, Some(project.path()));
    assert_eq!(link.operations(), ["start_capture"], "one at a time");
    link.commands.insert(
        1,
        LiveCommandState::Rejected {
            stale_runtime: false,
            message: "this game keeps no captures".to_owned(),
        },
    );
    view.update(&link, Some(project.path()), now);
    let status = view.text(now).status;
    assert!(
        status.contains("The game refused to start capturing: this game keeps no captures"),
        "{status}"
    );

    // Refused, it can be asked again.
    view.start_capture(&mut link, Some(project.path()));
    assert_eq!(link.operations(), ["start_capture", "start_capture"]);
    link.commands.insert(
        2,
        LiveCommandState::Lost {
            reason: "it went away".to_owned(),
        },
    );
    view.update(&link, Some(project.path()), now);
    assert!(view.text(now).status.contains("did not hear"));

    view.stop_capture(&mut link);
    assert!(view.text(now).status.contains("Nothing is being captured"));
    assert_eq!(link.operations().len(), 2);
}

/// A view told the game is capturing.
fn capturing(project: &Path, now: Instant) -> (RecordingView<u64>, Scripted) {
    let mut link = Scripted {
        status: live(),
        ..Default::default()
    };
    let mut view = RecordingView::default();
    view.start_capture(&mut link, Some(project));
    link.commands.insert(1, accepted());
    view.update(&link, Some(project), now);
    assert!(view.text(now).status.contains("Capturing"));
    (view, link)
}

#[test]
fn play_stopping_mid_capture_opens_the_log_it_leaves() {
    let project = tempfile::tempdir().unwrap();
    let now = Instant::now();
    let older = real_log(AudioCommandCaptureOptions::default());
    write_log(project.path(), "play-1.json", &older);
    let (mut view, mut link) = capturing(project.path(), now);

    link.status = None;
    view.update(&link, Some(project.path()), now);
    assert!(view.text(now).status.contains("writing its capture"));
    assert!(view.reading().is_none(), "The older log is not this one");

    write_log(project.path(), "play-2.json", &older);
    view.update(&link, Some(project.path()), now + Duration::from_secs(1));
    assert!(matches!(view.reading(), Some(Reading::Opening)));
    settled(&mut view, project.path());
    assert!(view.text(now).verdict.starts_with("play-2.json: exact replay."));
}

#[test]
fn a_log_that_never_comes_is_said_to_be_elsewhere() {
    let project = tempfile::tempdir().unwrap();
    let now = Instant::now();
    let (mut view, mut link) = capturing(project.path(), now);
    view.stop_capture(&mut link);
    link.commands.insert(2, accepted());
    view.update(&link, Some(project.path()), now);
    assert!(view.text(now).status.contains("writing its capture"));

    view.update(&link, Some(project.path()), now + LOG_PATIENCE);
    let status = view.text(now).status;
    assert!(status.contains("no log has come"), "{status}");
    assert!(status.contains("running elsewhere"), "{status}");
}

#[test]
fn what_is_not_a_recording_says_so() {
    let project = tempfile::tempdir().unwrap();
    let mut view: RecordingView = RecordingView::default();
    view.open_named(Some(project.path()));
    assert!(view.text(Instant::now()).status.contains("Name a recording"));

    let (missing, reading) = opened(project.path(), "gone.json");
    assert!(matches!(reading, Reading::Failed(_)), "{reading:?}");
    assert!(missing.text(Instant::now()).verdict.starts_with("gone.json: "));

    std::fs::create_dir_all(captures_dir(project.path())).unwrap();
    std::fs::write(captures_dir(project.path()).join("junk.json"), b"{}").unwrap();
    let (junk, reading) = opened(project.path(), "junk.json");
    assert!(matches!(reading, Reading::Failed(_)), "{reading:?}");
    let verdict = junk.text(Instant::now()).verdict;
    assert!(verdict.contains("This is not a recording"), "{verdict}");
}

#[test]
fn a_window_that_updates_before_its_canvas_mounts_has_nothing_to_write_and_does_not_fail() {
    use acacia_editor_rs::native::HostRequest;
    use acacia_editor_rs::{CodeLoadReason, LinkedEditorSession, LinkedEditors, json};
    use std::collections::BTreeSet;

    let project = tempfile::tempdir().unwrap();
    let linked = LinkedEditorSession::default();
    let failures = linked
        .initialize(
            &BTreeSet::from([env!("CARGO_CRATE_NAME").to_owned()]),
            Some(project.path()),
            &json!(null),
            CodeLoadReason::Initial,
            Box::new(|request| match request {
                HostRequest::ClaimToken => Ok(json!(1)),
                HostRequest::Editor { api, .. } if api == "Acacia.Editor.Session.Application.PlayModeState" => {
                    Ok(json!("Edit"))
                }
                HostRequest::Editor { api, .. } => Err(acacia_editor_protocol::EditorHostError {
                    kind: acacia_editor_protocol::EditorHostErrorKind::MissingRoute,
                    message: format!("unexpected host request {api}"),
                }),
                _ => Err(acacia_editor_protocol::EditorHostError {
                    kind: acacia_editor_protocol::EditorHostErrorKind::HostFailure,
                    message: "unexpected host request".into(),
                }),
            }),
        )
        .unwrap();
    assert_eq!(failures, json!([]));

    let id = "acacia-audio.capture";
    linked.call("windowOpen", &json!(id)).unwrap();
    linked.call("windowVisibility", &json!([id])).unwrap();
    linked.call("windowUpdate", &json!(0)).unwrap();
    linked.call("windowUpdate", &json!(1000)).unwrap();

    let snapshot = linked.call("windowSnapshot", &json!(null)).unwrap();
    assert_eq!(snapshot["failures"], json!([]), "{snapshot}");
}
