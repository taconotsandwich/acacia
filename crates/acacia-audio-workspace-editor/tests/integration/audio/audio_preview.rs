//! The audio preview in the running editor: what a selection opens, what asking
//! it to play starts, what Play takes back, and what letting go returns. No test
//! here opens a device. Each tells the preview which output to use and reads its
//! counters.

use std::time::{Duration, Instant};

use acacia_audio_media_editor::preview::{
    Audition, AuditionStatus, PreviewCounters, Transport, audition, audition_status,
    preview_counters,
};
use acacia_audio_session_editor::output::{PreviewOutput, set_preview_output};
use acacia_editor::{
    panels::ASSET_PREVIEW,
    presentation::{asset_structure::AssetStructurePanel, preview::asset_preview_context},
};

use super::audio_documents::{
    EVENT_PATH, MATERIAL_PATH, import_project, linked_editor, wav_of, write_documents,
};
use super::*;

const LONG: &str = "assets/long.wav";
const OTHER: &str = "assets/other.wav";
const GONE: &str = "assets/gone.wav";

/// What the panel shows and what the preview holds, at one moment.
#[derive(Debug)]
struct Seen {
    counters: PreviewCounters,
    panel: String,
    status: AuditionStatus,
}

impl Seen {
    fn opened(&self, path: &str) -> bool {
        self.panel.contains("48000 Hz")
            && self
                .status
                .clip
                .as_ref()
                .is_some_and(|clip| clip.path == path)
    }
}

struct Previews {
    app: App,
    thread: SessionThread,
    project: tempfile::TempDir,
    _root: acacia_core::Entity,
}

impl Previews {
    fn open(output: PreviewOutput) -> Self {
        crate::initialize_editor_registry();
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        write_documents(root);
        // A minute at 48 kHz, so a voice outlives anything a test waits for.
        for path in [LONG, OTHER, GONE] {
            std::fs::write(root.join(path), wav_of(48_000 * 60)).unwrap();
        }
        import_project(root);

        let (_, session) = acacia_editor_host::project_init::open_project(root).unwrap();
        let (mut app, thread, entity) = linked_editor(session);
        thread
            .handle()
            .with_services(move |services| {
                set_preview_output(output);
                services.dock().borrow_mut().select_panel(ASSET_PREVIEW);
                services
                    .reload_extensions(None)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            })
            .unwrap()
            .unwrap();
        run_until_idle(&mut app);
        thread
            .handle()
            .run_frames(Duration::from_millis(2), std::task::Waker::noop().clone());
        Self {
            app,
            thread,
            project,
            _root: entity,
        }
    }

    fn select(&self, path: &'static str) {
        self.thread
            .handle()
            .with_session(move |session| {
                let asset = session
                    .snapshot()
                    .assets
                    .iter()
                    .find(|asset| asset.path == path)
                    .unwrap_or_else(|| panic!("{path} was not imported"))
                    .id
                    .clone();
                assert!(session.select_asset(&asset).is_success());
            })
            .unwrap();
    }

    fn seen(&self) -> Seen {
        self.thread
            .handle()
            .with_services(|services| {
                let snapshot = services.session().borrow().snapshot();
                let structure = AssetStructurePanel::from_snapshot(&snapshot);
                let (_, detail, message, _) = asset_preview_context(&snapshot, &structure);
                Seen {
                    counters: preview_counters().read(),
                    panel: format!("{detail}\n{message}"),
                    status: audition_status(),
                }
            })
            .unwrap()
    }

    /// Let session frames, each of which asks the provider, run until `done`.
    /// Each look goes through the session thread, so a preview that held a
    /// frame up would hold the look up with it.
    fn settle(&mut self, what: &str, done: impl Fn(&Seen) -> bool) -> Seen {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let started = Instant::now();
            run_until_idle(&mut self.app);
            let seen = self.seen();
            if done(&seen) {
                return seen;
            }
            assert!(Instant::now() < deadline, "Never saw {what}: {seen:?}");
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "The session was held for {:?} while waiting for {what}",
                started.elapsed()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Ask the open clip to play, the way the Clip Audition window does.
    fn play(&self) {
        let heard = self
            .thread
            .handle()
            .with_services(|_| audition(Audition::Play))
            .unwrap();
        assert!(heard, "A preview hears it");
    }

    /// Select `path`, which opens it and plays nothing, then ask it to play.
    fn settle_playing(&mut self, path: &'static str) -> Seen {
        let before = self.seen().counters.auditions;
        self.select(path);
        let opened = self.settle(&format!("{path} open"), |seen| seen.opened(path));
        assert_eq!(opened.counters.voices, 0, "{opened:?}");
        assert_eq!(opened.counters.auditions, before, "{opened:?}");
        self.play();
        self.settle(&format!("{path} playing"), |seen| {
            seen.counters.voices == 1
                && seen.counters.auditions == before + 1
                && seen.status.transport == Transport::Playing
        })
    }

    fn settle_idle(&mut self) -> Seen {
        self.settle("the preview letting go", |seen| seen.counters.is_idle())
    }

    fn stop(mut self) {
        self.app.shutdown().unwrap();
        self.thread.stop().unwrap();
    }
}

#[test]
fn repeated_previews_and_switching_assets_return_to_the_baseline() {
    let _turn = managed_session_turn();
    let mut editor = Previews::open(PreviewOutput::Manual);
    assert!(editor.seen().counters.is_idle(), "Nothing runs until asked");

    for round in 0..3 {
        for path in [LONG, OTHER] {
            let seen = editor.settle_playing(path);
            assert_eq!(seen.counters.engines, 1, "{seen:?}");
            assert_eq!(seen.counters.loaded_clips, 1, "{seen:?}");
            assert_eq!(seen.counters.devices, 0, "{seen:?}");
            assert_eq!(seen.counters.workers, 1, "{seen:?}");
            assert!(seen.panel.contains("48000 Hz"), "{seen:?}");
        }
        // A document with nothing to audition takes the preview off the panel.
        editor.select(MATERIAL_PATH);
        let seen = editor.settle_idle();
        assert_eq!(seen.counters.engines, 0, "{seen:?}");
        assert_eq!(seen.counters.voices, 0, "{seen:?}");
        assert_eq!(seen.counters.loaded_clips, 0, "{seen:?}");
        assert_eq!(seen.counters.resident_bytes, 0, "{seen:?}");
        assert_eq!(seen.counters.auditions, (round + 1) * 2, "{seen:?}");
    }
    editor.stop();
}

#[test]
fn hiding_the_panel_releases_the_preview() {
    let _turn = managed_session_turn();
    let mut editor = Previews::open(PreviewOutput::Manual);
    editor.settle_playing(LONG);
    editor
        .thread
        .handle()
        .with_services(|services| {
            services
                .dock()
                .borrow_mut()
                .select_panel(acacia_editor::panels::VIEWPORT);
        })
        .unwrap();
    editor.settle_idle();
    editor.settle("the clip closed", |seen| seen.status.clip.is_none());
    editor.stop();
}

#[test]
fn an_event_auditions_the_clip_it_names() {
    let _turn = managed_session_turn();
    let mut editor = Previews::open(PreviewOutput::Manual);
    editor.select(EVENT_PATH);
    let seen = editor.settle("the event's clip", |seen| {
        seen.panel.contains("assets/step.wav") && seen.panel.contains("48000 Hz")
    });
    assert_eq!(seen.counters.devices, 0);
    assert!(seen.opened("assets/step.wav"), "{seen:?}");
    assert_eq!(seen.counters.auditions, 0, "Selecting plays nothing");
    editor.play();
    // The clip is 64 frames, so it is over soon and takes everything with it
    // while the event stays selected.
    editor.settle("the event's clip played out", |seen| {
        seen.counters.auditions == 1 && seen.counters.is_idle()
    });
    editor.stop();
}

#[test]
fn a_failed_preview_says_why_and_the_next_one_plays() {
    let _turn = managed_session_turn();
    let mut editor = Previews::open(PreviewOutput::Manual);
    std::fs::remove_file(editor.project.path().join(GONE)).unwrap();
    editor.select(GONE);
    let seen = editor.settle("the failure in the panel", |seen| {
        seen.panel
            .contains("Audio Preview could not preview this asset")
    });
    assert!(seen.counters.is_idle(), "{seen:?}");
    assert!(seen.panel.contains("gone.wav"), "{seen:?}");

    editor.settle_playing(LONG);
    editor.stop();
}

#[test]
fn a_host_with_no_device_shows_why_and_stays_usable() {
    let _turn = managed_session_turn();
    let mut editor = Previews::open(PreviewOutput::Unavailable);
    editor.select(LONG);
    let seen = editor.settle("the clip open", |seen| seen.opened(LONG));
    assert_eq!(seen.status.message, "", "Nothing has been asked of it");
    editor.play();
    let seen = editor.settle("the reason", |seen| {
        seen.status.message.contains("No sound:")
    });
    assert!(seen.counters.is_idle(), "{seen:?}");
    assert_eq!(seen.counters.devices, 0, "{seen:?}");
    assert!(seen.panel.contains("48000 Hz"), "{seen:?}");

    editor.select(OTHER);
    editor.settle("the next clip open", |seen| seen.opened(OTHER));
    editor.play();
    let seen = editor.settle("the next reason", |seen| {
        seen.status.message.contains("No sound:") && seen.counters.is_idle()
    });
    assert_eq!(seen.counters.auditions, 0, "{seen:?}");
    editor.stop();
}

#[test]
fn play_takes_the_output_and_stop_gives_it_back() {
    let _turn = managed_session_turn();
    let mut editor = Previews::open(PreviewOutput::Manual);
    editor
        .thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            session
                .install_play_backend(super::transport::Backend::default())
                .unwrap();
        })
        .unwrap();
    editor.settle_playing(LONG);

    editor
        .thread
        .handle()
        .with_session(|session| {
            assert!(session.enter_play_mode().unwrap().is_success());
        })
        .unwrap();
    let seen = editor.settle_idle();
    assert_eq!(seen.counters.voices, 0, "{seen:?}");
    assert_eq!(seen.counters.devices, 0, "{seen:?}");

    // A selection made during Play opens nothing until Play is over.
    editor.select(OTHER);
    let seen = editor.settle("the wait explained", |seen| {
        seen.panel.contains("Previews wait while the game plays")
    });
    assert_eq!(seen.counters.engines, 0, "{seen:?}");

    editor
        .thread
        .handle()
        .with_session(|session| {
            assert!(session.exit_play_mode().unwrap().is_success());
        })
        .unwrap();
    run_until_idle(&mut editor.app);
    editor.settle_playing(LONG);
    editor.stop();
}

#[test]
fn reloading_extensions_starts_the_preview_over() {
    let _turn = managed_session_turn();
    let mut editor = Previews::open(PreviewOutput::Manual);
    editor.settle_playing(LONG);

    let counters = editor
        .thread
        .handle()
        .with_services(|services| {
            services.reload_extensions(None).unwrap();
            preview_counters().read()
        })
        .unwrap();
    assert!(counters.is_idle(), "{counters:?}");

    // The panel asks whatever provider is there now, a new one on a new thread.
    editor.settle("the clip open after the reload", |seen| seen.opened(LONG));
    editor.play();
    let seen = editor.settle("the preview after the reload", |seen| {
        seen.counters.voices == 1
    });
    assert_eq!(seen.counters.workers, 1, "{seen:?}");
    editor.stop();
}

#[test]
fn closing_the_project_lets_go_of_everything() {
    let _turn = managed_session_turn();
    let mut editor = Previews::open(PreviewOutput::Manual);
    editor.settle_playing(LONG);
    let counters = editor
        .thread
        .handle()
        .with_services(|_| preview_counters())
        .unwrap();
    assert_eq!(counters.read().workers, 1);

    editor.stop();
    let left = counters.read();
    assert!(left.is_idle(), "{left:?}");
    assert_eq!(left.workers, 0, "{left:?}");
}
