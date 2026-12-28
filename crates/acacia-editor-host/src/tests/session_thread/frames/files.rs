//! What the panels show from files reaches an idle frontend once the files
//! change on disk, and an idle session whose files stay put publishes nothing.

use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor::{
    package::{FileFact, FileFactsProvider},
    project::{open_project_dir_from_state, read_data_document},
    state::TimelinePanelView,
};

use super::*;
use crate::launcher::tests::{FileLauncher, list_as_recent};

/// The selected timeline's duration on the Timeline panel, standing in for
/// the timeline package's file fact, which this crate does not link.
struct TimelineDuration(TimelinePanelView);

impl FileFact for TimelineDuration {
    fn fill(self: Box<Self>, snapshot: &mut EditorPanelSnapshot) {
        snapshot.timeline_panel = Some(self.0);
    }
}

const TIMELINE_DURATION: FileFactsProvider = FileFactsProvider {
    package: "acacia-timeline",
    read: read_timeline_duration,
    of: published_timeline_duration,
};

fn read_timeline_duration(session: &EditorSession) -> Option<Box<dyn FileFact>> {
    let state = session.editor_state();
    let asset = state.selected_asset()?;
    let project_dir = open_project_dir_from_state(state).ok()?;
    let (kind, document) = read_data_document(&project_dir, &asset.path)?;
    if kind != acacia_import::TIMELINE_ASSET_TYPE {
        return None;
    }
    let duration = document.get("duration").and_then(|value| {
        value
            .as_float()
            .or_else(|| value.as_integer().map(|value| value as f64))
    })?;
    Some(Box::new(TimelineDuration(TimelinePanelView {
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        is_tween: false,
        revision: String::new(),
        context_label: String::new(),
        status_label: String::new(),
        editable: true,
        playback_enabled: false,
        track_types: Vec::new(),
        duration: duration as f32,
        tracks: Vec::new(),
        clips: Vec::new(),
        markers: Vec::new(),
    })))
}

fn published_timeline_duration(snapshot: &EditorPanelSnapshot) -> Option<Box<dyn FileFact>> {
    let view = snapshot.timeline_panel.clone().filter(|view| !view.is_tween)?;
    Some(Box::new(TimelineDuration(view)))
}

/// A live session on a project with one timeline, four seconds long and
/// selected, and the path of the timeline's source file.
fn timeline_session(
    temp: &tempfile::TempDir,
    launcher: FileLauncher,
) -> (SessionThread, std::path::PathBuf, acacia_console::LogCollectorSender) {
    crate::initialize_editor_registry();
    let root = temp.path().join("timelines");
    EditorSession::create_project(&root, None).unwrap();
    let source = root.join("assets/timelines/Shot.acaciadata");
    let written = source.clone();
    let (thread, logs) = live_session_of(move || {
        let (session, _) = EditorSession::open_project(&root, None).unwrap();
        let mut session = session.with_launcher(launcher);
        std::fs::create_dir_all(written.parent().unwrap()).unwrap();
        std::fs::write(
            &written,
            format!(
                "type = \"{}\"\nschema = \"acacia.timeline\"\nduration = 4\n",
                acacia_import::TIMELINE_ASSET_TYPE
            ),
        )
        .unwrap();
        let created = session.import_asset("assets/timelines/Shot.acaciadata");
        assert!(created.is_success(), "{}", created.message);
        let shot = session
            .assets()
            .iter()
            .find(|asset| asset.name == "Shot.acaciadata")
            .unwrap()
            .id
            .clone();
        assert!(session.select_asset(&shot).is_success());
        session
    });
    (thread, source, logs)
}

/// Wait until the published snapshot `shows` what the test looks for, and say
/// whether that happened before [`HANDOFF_TIMEOUT`].
pub(super) fn publishes(handle: &SessionHandle, shows: impl Fn(&EditorPanelSnapshot) -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < HANDOFF_TIMEOUT {
        if shows(&handle.read().snapshot) {
            return true;
        }
        std::thread::sleep(TICK);
    }
    false
}

fn timeline_duration(snapshot: &EditorPanelSnapshot) -> Option<f32> {
    snapshot.timeline_panel.as_ref().map(|panel| panel.duration)
}

#[test]
fn an_idle_live_session_shows_recents_another_window_wrote() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let launcher = launcher_in(&temp.path().join("user"));
    let elsewhere = temp.path().join("Elsewhere");
    let shared = launcher.clone();
    let (thread, _logs) = live_session_of(move || EditorSession::default().with_launcher(shared));
    let handle = thread.handle();
    watched(&handle);
    assert!(settles(&handle), "an idle session keeps finding news");

    list_as_recent(&launcher, &[&elsewhere]);

    assert!(
        publishes(&handle, |snapshot| snapshot
            .recent_projects
            .iter()
            .any(|project| project.name == "Elsewhere")),
        "the recents on disk never reached the frontend"
    );
    thread.stop().unwrap();
}

#[test]
fn an_idle_live_session_shows_player_settings_another_editor_wrote() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("player");
    let launcher = launcher_in(&temp.path().join("user"));
    EditorSession::create_project(&root, None).unwrap();
    let settings = root.join("settings/player/player.acaciadata");
    let (thread, _logs) = live_session_of(move || {
        let (session, _) = EditorSession::open_project(&root, None).unwrap();
        session.with_launcher(launcher)
    });
    let handle = thread.handle();
    watched(&handle);
    assert!(settles(&handle), "an idle session keeps finding news");

    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(&settings, "default_width = 640\ndefault_height = 360\n").unwrap();

    assert!(
        publishes(&handle, |snapshot| snapshot.player_window_size == (640, 360)),
        "the player settings on disk never reached the frontend"
    );
    thread.stop().unwrap();
}

#[test]
fn an_idle_live_session_offers_the_plans_another_editor_wrote() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("plans");
    let launcher = launcher_in(&temp.path().join("user"));
    EditorSession::create_project(&root, None).unwrap();
    let manifest = acacia_project::manifest::find_project_manifest(std::path::Path::new(&root)).unwrap();
    let (thread, _logs) = live_session_of(move || {
        let (session, _) = EditorSession::open_project(&root, None).unwrap();
        session.with_launcher(launcher)
    });
    let handle = thread.handle();
    watched(&handle);
    assert!(settles(&handle), "an idle session keeps finding news");

    let authored = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(
        &manifest,
        format!("{authored}\n[[plans.solo.instance]]\nname = \"one\"\n"),
    )
    .unwrap();

    assert!(
        publishes(&handle, |snapshot| {
            let plans = snapshot.play_plans.options.iter();
            plans.map(|plan| plan.name.as_str()).eq(["Client", "solo"])
        }),
        "the plans on disk never reached the frontend"
    );
    thread.stop().unwrap();
}

#[test]
fn an_idle_live_session_shows_a_timeline_edited_on_disk() {
    let temp = tempfile::tempdir().unwrap();
    let (thread, source, _logs) = timeline_session(&temp, launcher_in(&temp.path().join("user")));
    let handle = thread.handle();
    watched(&handle);
    assert!(settles(&handle), "an idle session keeps finding news");
    assert_eq!(timeline_duration(&handle.read().snapshot), Some(4.0));

    let authored = std::fs::read_to_string(&source).unwrap();
    assert!(authored.contains("duration = 4\n"), "{authored}");
    std::fs::write(&source, authored.replace("duration = 4\n", "duration = 6\n")).unwrap();

    assert!(
        publishes(&handle, |snapshot| timeline_duration(snapshot) == Some(6.0)),
        "the timeline on disk never reached the frontend"
    );
    thread.stop().unwrap();
}

#[test]
fn an_idle_live_session_whose_files_stay_put_publishes_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let launcher = launcher_in(&temp.path().join("user"));
    list_as_recent(&launcher, &[&temp.path().join("Elsewhere")]);
    let (thread, _source, _logs) = timeline_session(&temp, launcher);
    let handle = thread.handle();
    watched(&handle);
    assert!(settles(&handle), "an idle session keeps finding news");
    let version = handle.version();

    std::thread::sleep(RESCANS);

    assert_eq!(
        handle.version(),
        version,
        "files that did not change have nothing to publish"
    );
    let snapshot = handle.read().snapshot;
    assert_eq!(snapshot.recent_projects.len(), 1);
    assert_eq!(timeline_duration(&snapshot), Some(4.0));
    thread.stop().unwrap();
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TIMELINE_DURATION);
}
