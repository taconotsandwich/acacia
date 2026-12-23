//! A lock belongs to the open file, so an editor this process stands in for
//! conflicts with a second one just as another process would.

use std::error;
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

const MODES: [HostMode; 2] = [HostMode::Live, HostMode::Headless];

fn endpoint(session: &str) -> EditorEndpoint {
    EditorEndpoint {
        session: session.into(),
        socket: PathBuf::from("/run/editor.sock"),
    }
}

fn record(mode: HostMode, endpoint: Option<EditorEndpoint>) -> EditorRecord {
    EditorRecord {
        pid: std::process::id(),
        mode,
        endpoint,
    }
}

/// The record of the editor that has `project` open.
fn open_record(project: &Path) -> EditorRecord {
    let editor = find_editor(project).unwrap().expect("an editor has the project open");
    editor.record.expect("the open editor has a record")
}

/// Hold the lock of `project` as an editor that wrote no record.
fn hold_without_record(project: &Path) -> FileLock {
    fs::create_dir_all(editor_dir(project)).unwrap();
    FileLock::try_lock(File::create(lock_path(project)).unwrap()).unwrap()
}

#[test]
fn the_files_are_named_in_the_project() {
    let project = Path::new("game");
    let editor = project.join(".acacia").join("editor");
    assert_eq!(editor_dir(project), editor);
    assert_eq!(lock_path(project), editor.join("editor.lock"));
    assert_eq!(record_path(project), editor.join("editor.json"));
}

#[test]
fn a_record_is_written_with_its_mode_and_endpoint() {
    let written = serde_json::to_value(record(HostMode::Live, Some(endpoint("agent-1")))).unwrap();
    assert_eq!(
        written,
        serde_json::json!({
            "pid": std::process::id(),
            "mode": HostMode::Live.as_str(),
            "endpoint": {"session": "agent-1", "socket": "/run/editor.sock"}
        })
    );
    let headless = serde_json::to_value(record(HostMode::Headless, None)).unwrap();
    assert_eq!(headless["mode"], HostMode::Headless.as_str());
    assert!(headless["endpoint"].is_null());
}

#[test]
fn a_second_editor_is_refused_and_told_which_is_open() {
    for first in MODES {
        for second in MODES {
            let project = tempfile::tempdir().unwrap();
            let open = EditorLock::acquire(project.path(), first).unwrap();

            let refused = EditorLock::acquire(project.path(), second).unwrap_err();

            let EditorLockError::AlreadyOpen { editor, .. } = &refused else {
                panic!("{refused}");
            };
            assert_eq!(editor.record, Some(record(first, None)));
            let kind = match first {
                HostMode::Live => "windowed",
                HostMode::Headless => "headless",
            };
            assert_eq!(
                refused.to_string(),
                format!(
                    "project '{}' is already open in the {kind} editor with process id {}",
                    project.path().canonicalize().unwrap().display(),
                    std::process::id()
                )
            );
            assert_eq!(
                open_record(project.path()),
                record(first, None),
                "the refused editor left the open one's record alone"
            );
            drop(open);
            EditorLock::acquire(project.path(), second).unwrap();
        }
    }
}

#[test]
fn a_record_beside_a_free_lock_names_no_editor() {
    let project = tempfile::tempdir().unwrap();
    assert_eq!(find_editor(project.path()).unwrap(), None);
    assert_eq!(find_editor(&project.path().join("missing")).unwrap(), None);

    // What an editor that was killed leaves behind.
    drop(hold_without_record(project.path()));
    let left = record(HostMode::Live, Some(endpoint("dead")));
    fs::write(record_path(project.path()), serde_json::to_vec(&left).unwrap()).unwrap();
    assert_eq!(find_editor(project.path()).unwrap(), None);

    let _open = EditorLock::acquire(project.path(), HostMode::Headless).unwrap();
    assert_eq!(open_record(project.path()), record(HostMode::Headless, None));
}

#[test]
fn a_project_is_closed_until_an_editor_opens_it() {
    let project = tempfile::tempdir().unwrap();
    ensure_closed(project.path()).unwrap();

    let _open = EditorLock::acquire(project.path(), HostMode::Live).unwrap();
    let refused = ensure_closed(project.path()).unwrap_err();
    assert!(
        matches!(
            &refused,
            EditorLockError::AlreadyOpen { project: named, editor }
                if named == project.path() && editor.record == Some(record(HostMode::Live, None))
        ),
        "{refused}"
    );
}

#[test]
fn a_project_whose_folder_is_a_file_has_no_editor() {
    let project = tempfile::tempdir().unwrap();
    let file = project.path().join("file");
    fs::write(&file, "").unwrap();
    assert_eq!(find_editor(&file).unwrap(), None);
}

#[test]
fn closing_removes_the_record_and_keeps_the_lock_file() {
    let project = tempfile::tempdir().unwrap();
    let open = EditorLock::acquire(project.path(), HostMode::Live).unwrap();
    assert!(record_path(project.path()).exists());
    drop(open);
    assert!(!record_path(project.path()).exists());
    assert!(lock_path(project.path()).exists());
    assert_eq!(find_editor(project.path()).unwrap(), None);
}

#[test]
fn an_editor_without_a_readable_record_is_still_open() {
    let project = tempfile::tempdir().unwrap();
    let _open = hold_without_record(project.path());
    let nameless = OpenEditor { record: None };
    assert_eq!(find_editor(project.path()).unwrap(), Some(nameless.clone()));
    assert_eq!(nameless.to_string(), "an editor that is starting or closing");

    fs::write(record_path(project.path()), "{").unwrap();
    assert_eq!(find_editor(project.path()).unwrap(), Some(nameless.clone()));

    let started = Instant::now();
    let refused = EditorLock::acquire(project.path(), HostMode::Live).unwrap_err();
    assert!(
        started.elapsed() >= RECORD_WAIT,
        "it gave the holder time to say who it is"
    );
    assert!(
        matches!(&refused, EditorLockError::AlreadyOpen { editor, .. } if *editor == nameless),
        "{refused}"
    );
}

/// The first editor holds the lock and has yet to write its record when the
/// second one looks.
#[test]
fn an_editor_caught_before_its_record_is_named_once_it_wrote_it() {
    let project = tempfile::tempdir().unwrap();
    let _open = hold_without_record(project.path());
    let path = record_path(project.path());
    let first = record(HostMode::Live, None);
    let writer = thread::spawn({
        let first = first.clone();
        move || {
            thread::sleep(Duration::from_millis(50));
            write_atomically(&path, &first).unwrap();
        }
    });

    let refused = EditorLock::acquire(project.path(), HostMode::Headless).unwrap_err();

    writer.join().unwrap();
    assert!(
        matches!(&refused, EditorLockError::AlreadyOpen { editor, .. } if editor.record == Some(first)),
        "{refused}"
    );
}

/// The first editor removed its record and has yet to release the lock when
/// the second one looks.
#[test]
fn an_editor_caught_closing_is_waited_out() {
    let project = tempfile::tempdir().unwrap();
    let closing = hold_without_record(project.path());
    let closer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        drop(closing);
    });
    EditorLock::acquire(project.path(), HostMode::Headless).unwrap();
    closer.join().unwrap();
}

#[test]
fn a_look_at_the_lock_is_waited_out() {
    let project = tempfile::tempdir().unwrap();
    drop(hold_without_record(project.path()));
    let look = FileLock::try_lock_shared(File::open(lock_path(project.path())).unwrap()).unwrap();
    let looker = thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        drop(look);
    });
    let _open = EditorLock::acquire(project.path(), HostMode::Live).unwrap();
    looker.join().unwrap();
    assert_eq!(open_record(project.path()), record(HostMode::Live, None));
}

/// A look that begins after an editor died finds the lock free or held by a
/// later editor, and never held beside the record the dead one left.
#[test]
fn a_dead_editors_record_is_never_read_beside_a_held_lock() {
    const EDITORS: u32 = 200;
    // Far above any process id, so that no record is taken for a dead one.
    const FIRST_PID: u32 = u32::MAX - EDITORS;
    let project = tempfile::tempdir().unwrap();
    drop(hold_without_record(project.path()));
    let dead = AtomicU32::new(0);
    thread::scope(|scope| {
        let editors = scope.spawn(|| {
            for editor in 0..EDITORS {
                let lock = FileLock::lock(File::open(lock_path(project.path())).unwrap()).unwrap();
                let mut left = record(HostMode::Live, Some(endpoint("dead")));
                left.pid = FIRST_PID + editor;
                write_atomically(&record_path(project.path()), &left).unwrap();
                drop(lock);
                dead.store(editor + 1, Ordering::Release);
                drop(EditorLock::acquire(project.path(), HostMode::Headless).unwrap());
            }
        });
        while !editors.is_finished() {
            let dead = dead.load(Ordering::Acquire);
            if let Some(record) = find_editor(project.path()).unwrap().and_then(|editor| editor.record) {
                assert!(
                    !(FIRST_PID..FIRST_PID + dead).contains(&record.pid),
                    "the record of a dead editor stood beside a held lock"
                );
            }
        }
        editors.join().unwrap();
    });
}

#[test]
fn a_folder_that_cannot_hold_the_lock_is_an_error() {
    let project = tempfile::tempdir().unwrap();
    let missing = project.path().join("missing");
    let error = EditorLock::acquire(&missing, HostMode::Live).unwrap_err();
    assert!(
        matches!(&error, EditorLockError::IO { project, .. } if *project == missing),
        "{error}"
    );
    assert!(!missing.exists(), "a project that is not there is not made");

    fs::write(project.path().join(".acacia"), "").unwrap();
    let error = EditorLock::acquire(project.path(), HostMode::Live).unwrap_err();
    assert!(matches!(error, EditorLockError::IO { .. }), "{error}");
    assert!(error::Error::source(&error).is_some());
    assert!(error.to_string().contains("could not use the editor lock"), "{error}");
}

#[cfg(unix)]
#[test]
fn every_path_to_a_project_reaches_one_lock() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("game");
    let link = root.path().join("link");
    fs::create_dir(&project).unwrap();
    std::os::unix::fs::symlink(&project, &link).unwrap();
    let dotted = root.path().join("link/../game/.");

    let presence = EditorPresence::open(&link, HostMode::Live).unwrap();

    for path in [&project, &link, &dotted] {
        assert_eq!(open_record(path), record(HostMode::Live, None), "{}", path.display());
        assert!(matches!(
            EditorLock::acquire(path, HostMode::Headless),
            Err(EditorLockError::AlreadyOpen { .. })
        ));
        assert!(
            presence.claim(path).unwrap().is_none(),
            "{} is the project the editor has open",
            path.display()
        );
    }
}

#[test]
fn an_editor_is_recorded_with_its_endpoint_while_it_answers() {
    let project = tempfile::tempdir().unwrap();
    let presence = EditorPresence::open(project.path(), HostMode::Headless).unwrap();
    assert_eq!(open_record(project.path()), record(HostMode::Headless, None));

    presence.answer_on(Some(endpoint("agent-1"))).unwrap();
    assert_eq!(
        open_record(project.path()),
        record(HostMode::Headless, Some(endpoint("agent-1")))
    );
    presence.answer_on(None).unwrap();
    assert_eq!(open_record(project.path()), record(HostMode::Headless, None));

    presence.release();
    assert_eq!(find_editor(project.path()).unwrap(), None);
}

#[test]
fn an_editor_that_changes_projects_holds_the_lock_of_the_one_it_has_open() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let presence = EditorPresence::new(HostMode::Live);
    presence.answer_on(Some(endpoint("agent-1"))).unwrap();

    let claim = presence.claim(first.path()).unwrap().expect("nothing is open yet");
    presence.hold(claim).unwrap();
    let answering = record(HostMode::Live, Some(endpoint("agent-1")));
    assert_eq!(open_record(first.path()), answering);

    // A project that is claimed and then fails to open is let go again.
    let claim = presence.claim(second.path()).unwrap().expect("another project");
    assert_eq!(open_record(second.path()), record(HostMode::Live, None));
    drop(claim);
    assert_eq!(find_editor(second.path()).unwrap(), None);
    assert_eq!(open_record(first.path()), answering);

    let claim = presence.claim(second.path()).unwrap().expect("another project");
    presence.hold(claim).unwrap();
    assert_eq!(open_record(second.path()), answering);
    assert_eq!(find_editor(first.path()).unwrap(), None);

    drop(presence);
    assert_eq!(find_editor(second.path()).unwrap(), None);
}

#[test]
fn the_locks_change_hands_even_when_the_record_cannot_be_written() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let presence = EditorPresence::open(first.path(), HostMode::Live).unwrap();
    let claim = presence.claim(second.path()).unwrap().expect("another project");
    fs::create_dir(record_path(second.path()).with_extension("json.tmp")).unwrap();

    presence.hold(claim).unwrap_err();

    assert_eq!(find_editor(first.path()).unwrap(), None);
    assert_eq!(open_record(second.path()), record(HostMode::Live, None));
}

#[test]
fn a_project_open_elsewhere_cannot_be_claimed() {
    let own = tempfile::tempdir().unwrap();
    let taken = tempfile::tempdir().unwrap();
    let _other = EditorLock::acquire(taken.path(), HostMode::Headless).unwrap();
    let presence = EditorPresence::open(own.path(), HostMode::Live).unwrap();

    assert!(matches!(
        presence.claim(taken.path()),
        Err(EditorLockError::AlreadyOpen { .. })
    ));
    assert_eq!(open_record(own.path()), record(HostMode::Live, None));
}
