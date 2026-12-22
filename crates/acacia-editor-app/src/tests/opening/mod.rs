use super::*;
use acacia_editor_protocol::editor_lock::{EditorLock, editor_dir, find_editor};

fn open(project: &Path) -> Result<Opening, OpeningError> {
    Opening::from_args([project.as_os_str().to_owned()])
}

fn write_project(root: &Path) -> PathBuf {
    let project = root.join("game");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join("acacia.toml"), "[project]\nname = \"game\"\n").unwrap();
    project
}

#[test]
fn a_windowed_editor_refuses_a_project_that_either_kind_has_open_and_names_it() {
    for (mode, kind) in [(HostMode::Live, "windowed"), (HostMode::Headless, "headless")] {
        let temp = tempfile::tempdir().unwrap();
        let project = write_project(temp.path());
        let first = EditorLock::acquire(&project, mode).unwrap();

        let refused = open(&project).unwrap_err();

        assert!(
            matches!(&refused, OpeningError::EditorLock(EditorLockError::AlreadyOpen { .. })),
            "{refused}"
        );
        assert!(std::error::Error::source(&refused).is_some());
        assert!(
            refused.to_string().ends_with(&format!(
                "is already open in the {kind} editor with process id {}",
                std::process::id()
            )),
            "{refused}"
        );
        drop(first);
        open(&project).unwrap();
    }
}

#[test]
fn an_opening_editor_holds_the_lock_of_its_project_whether_or_not_a_launcher_started_it() {
    let temp = tempfile::tempdir().unwrap();
    let project = write_project(temp.path());

    let opening = open(&project.join("acacia.toml")).unwrap();

    let record = find_editor(&project).unwrap().unwrap().record.unwrap();
    assert_eq!((record.pid, record.mode), (std::process::id(), HostMode::Live));
    assert_eq!(record.endpoint, None);
    assert_eq!(opening.project, project.join("acacia.toml"));
    drop(opening);
    assert_eq!(find_editor(&project).unwrap(), None);
}

#[test]
fn a_folder_with_no_project_is_opened_without_a_lock() {
    let temp = tempfile::tempdir().unwrap();
    open(temp.path()).unwrap();
    open(&temp.path().join("missing")).unwrap();
    assert!(!editor_dir(temp.path()).exists());
}

#[test]
fn an_argument_the_editor_does_not_know_is_refused_before_any_lock() {
    let error = Opening::from_args(["--unknown".into()]).unwrap_err();
    let OpeningError::Arguments(EditorArgsError::UnknownArgument(argument)) = &error else {
        panic!("{error}");
    };
    assert_eq!(argument, "--unknown");
    assert_eq!(error.to_string(), "unknown editor argument: --unknown");
    assert!(std::error::Error::source(&error).is_some());
}
