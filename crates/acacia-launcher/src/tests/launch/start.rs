use std::fs;
use std::sync::atomic::Ordering;

use acacia_editor_protocol::editor_lock::EditorLock;
use acacia_editor_protocol::startup::StartupEvent;
use acacia_editor_protocol::startup::report::StartupReport;
use tempfile::TempDir;

use super::*;
use crate::sessions::process_is_running;
use crate::test_support::{fake_tool, stand_in_endpoint, stand_in_install, wait_until_gone};

/// An editor that runs until the folder of its project is gone.
const RUNS_WITH_ITS_PROJECT: &str = "while [ -d \"$ACACIA_EDITOR_PROJECT\" ]; do sleep 0.05; done";

/// A project folder, and the store and settings that open it.
struct Fixture {
    temp: TempDir,
    store: LauncherStore,
    config: LauncherConfig,
    project: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let store = LauncherStore::at(temp.path().join("state"));
        let project = temp.path().join("project");
        fs::create_dir(&project).unwrap();
        Self {
            config: store.load_config().unwrap().config,
            store,
            project,
            temp,
        }
    }

    /// The program that ships with an editor that runs `script`.
    fn program(&self, script: &str) -> PathBuf {
        fake_tool(self.temp.path(), Tool::Editor, script).with_file_name(Tool::Launcher.file_name())
    }

    fn windowed(&mut self, program: &Path) -> Result<StartingEditor, LauncherError> {
        StartingEditor::windowed(&self.store, &mut self.config, program, self.project.clone())
    }

    /// Record `event` in place of the editor `pid`.
    fn report(&self, pid: u32, event: StartupEvent) {
        let files = self.store.startup_files(&self.project);
        StartupReport::to_dir(files, pid).unwrap().record(event);
    }
}

fn pid(starting: &StartingEditor) -> u32 {
    match &starting.launch {
        StartingLaunch::Windowed { launch, .. } => launch.child.id(),
        StartingLaunch::Headless(launch) => launch.child.id(),
    }
}

fn follow(starting: StartingEditor) -> Result<StartedEditor, LauncherError> {
    starting.follow(&AtomicBool::new(false), &|_, _| {})
}

#[test]
fn a_windowed_editor_is_followed_until_it_is_ready() {
    let mut fixture = Fixture::new();
    let program = stand_in_install(fixture.temp.path());

    let starting = fixture.windowed(&program).unwrap();
    let pid = pid(&starting);
    let started = follow(starting).unwrap();

    assert_eq!(
        started,
        StartedEditor {
            project: fixture.project.clone(),
            record: EditorRecord {
                pid,
                mode: HostMode::Live,
                endpoint: None,
            },
        }
    );
    assert_eq!(
        started.to_string(),
        format!(
            "{} is open in the windowed editor with process id {pid}",
            fixture.project.display()
        )
    );
    assert_eq!(fixture.config.recent_projects[0].path, fixture.project);

    let Err(again) = fixture.windowed(&program) else {
        panic!("the editor that started has the project open");
    };
    assert!(
        matches!(&again, LauncherError::ProjectInUse { editor, .. }
            if editor.record.as_ref().is_some_and(|record| record.pid == pid)),
        "{again}"
    );

    fs::remove_dir_all(&fixture.project).unwrap();
    wait_until_gone(pid);
}

/// The editor is ready only once the step it was on has been told.
#[test]
fn a_windowed_start_tells_the_step_its_editor_is_on() {
    let mut fixture = Fixture::new();
    let program = fixture.program(RUNS_WITH_ITS_PROJECT);
    let starting = fixture.windowed(&program).unwrap();
    let pid = pid(&starting);
    let editor = StartupReport::to_dir(fixture.store.startup_files(&fixture.project), pid).unwrap();
    editor.record(StartupEvent::Step {
        step: StartupStep::Project,
        detail: String::new(),
    });

    let reports = Mutex::new(Vec::new());
    starting
        .follow(&AtomicBool::new(false), &|fraction, step| {
            reports.lock().unwrap().push((fraction, step.to_owned()));
            editor.record(StartupEvent::Ready);
        })
        .unwrap();

    let reports = reports.into_inner().unwrap();
    let [(fraction, step)] = reports.as_slice() else {
        panic!("{reports:?}");
    };
    assert!((0.0..=1.0).contains(fraction), "{fraction}");
    assert_eq!(step, step_title(StartupStep::Project));
    fs::remove_dir_all(&fixture.project).unwrap();
    wait_until_gone(pid);
}

#[test]
fn a_headless_editor_is_followed_until_it_answers() {
    let fixture = Fixture::new();
    let program = stand_in_install(fixture.temp.path());

    let starting = StartingEditor::headless(&program, fixture.project.clone(), &HeadlessOptions::default()).unwrap();
    let pid = pid(&starting);
    let reports = Mutex::new(Vec::new());
    let started = starting
        .follow(&AtomicBool::new(false), &|fraction, step| {
            reports.lock().unwrap().push((fraction, step.to_owned()));
        })
        .unwrap();

    assert_eq!(started.project, fixture.project);
    assert_eq!((started.record.pid, started.record.mode), (pid, HostMode::Headless));
    assert_eq!(started.record.endpoint, Some(stand_in_endpoint()));
    assert_eq!(reports.into_inner().unwrap(), [(0.0, "Open project".to_owned())]);

    fs::remove_dir_all(&fixture.project).unwrap();
    wait_until_gone(pid);
}

#[test]
fn a_project_another_editor_holds_is_refused_and_not_listed() {
    let mut fixture = Fixture::new();
    let _editor = EditorLock::acquire(&fixture.project, HostMode::Headless).unwrap();
    let program = fixture.program("exit 1");

    let Err(error) = fixture.windowed(&program) else {
        panic!("another editor has the project open");
    };

    let said = error.to_string();
    let holder = format!("the headless editor with process id {}", std::process::id());
    assert!(
        said.contains(&fixture.project.display().to_string()) && said.contains(&holder),
        "{said}"
    );
    assert!(fixture.config.recent_projects.is_empty());
}

#[test]
fn an_editor_that_cannot_open_its_project_says_why_and_stays_up() {
    let mut fixture = Fixture::new();
    let program = fixture.program(RUNS_WITH_ITS_PROJECT);

    let starting = fixture.windowed(&program).unwrap();
    let pid = pid(&starting);
    fixture.report(
        pid,
        StartupEvent::Failed {
            reason: "missing world".into(),
        },
    );
    let error = follow(starting).unwrap_err();

    assert!(
        matches!(&error, LauncherError::ProjectNotOpened(reason) if reason == "missing world"),
        "{error}"
    );
    assert!(process_is_running(pid), "the editor shows why");
    fs::remove_dir_all(&fixture.project).unwrap();
    wait_until_gone(pid);
}

#[test]
fn an_editor_that_exits_gives_its_status_and_the_end_of_its_log() {
    let mut fixture = Fixture::new();
    let program = fixture.program("echo 'no graphics device' >&2\nexit 4");

    let error = follow(fixture.windowed(&program).unwrap()).unwrap_err();

    let LauncherError::EditorExited { status, output, log } = &error else {
        panic!("{error}");
    };
    assert!(status.contains('4'), "{status}");
    assert_eq!(output, "no graphics device");
    assert_eq!(fs::read_to_string(log).unwrap(), "no graphics device\n");
}

#[test]
fn stopping_a_start_stops_its_editor() {
    let mut fixture = Fixture::new();
    let program = fixture.program("exec sleep 30");
    let starting = fixture.windowed(&program).unwrap();
    let pid = pid(&starting);
    let stop = AtomicBool::new(false);
    stop.store(true, Ordering::Relaxed);

    let error = starting.follow(&stop, &|_, _| {}).unwrap_err();

    assert!(matches!(error, LauncherError::StartCancelled), "{error}");
    wait_until_gone(pid);
}

#[test]
fn an_editor_that_does_not_ship_with_the_program_is_named() {
    let mut fixture = Fixture::new();
    let program = fixture.temp.path().join(Tool::Launcher.file_name());
    let headless = StartingEditor::headless(&program, fixture.project.clone(), &HeadlessOptions::default());

    for (starting, tool) in [(headless, Tool::Cli), (fixture.windowed(&program), Tool::Editor)] {
        let Err(error) = starting else {
            panic!("no {tool:?} ships with the program");
        };
        let expected = program.with_file_name(tool.file_name()).display().to_string();
        assert!(
            matches!(&error, LauncherError::EditorNotFound(path) if *path == expected),
            "{error}"
        );
    }
    assert!(!fixture.project.join(".acacia").exists());
}
