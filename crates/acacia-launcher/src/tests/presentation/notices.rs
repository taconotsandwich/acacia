use super::*;

#[test]
fn a_file_set_aside_names_both_files_and_where_it_could_not_be_read() {
    let entry = SetAside {
        file: PathBuf::from("/data/launcher.toml"),
        moved_to: PathBuf::from("/data/launcher.toml.unreadable-20261128-021500"),
        error: "TOML parse error at line 3, column 1\n  |\n3 | garbage\n  | ^\nexpected `.`, `=`\n".into(),
    };

    let notice = set_aside(&entry);
    assert_eq!(notice.tone, NoticeTone::Warn);
    assert_eq!(
        notice.text,
        "Couldn't read launcher.toml (TOML parse error at line 3, column 1: expected `.`, `=`). \
         Set it aside as launcher.toml.unreadable-20261128-021500 and started fresh."
    );
    assert_eq!(
        notice.action,
        Some(NoticeAction::Reveal {
            label: "Reveal",
            path: entry.moved_to.clone(),
        })
    );
    assert!(notice.dismissable);

    let one_line = SetAside {
        error: "permission denied".into(),
        ..entry
    };
    assert!(set_aside(&one_line).text.contains("(permission denied)"));
}

#[test]
fn a_missing_editor_stays_while_an_unreadable_package_list_can_be_dismissed() {
    let missing = editor_problem(&LauncherError::EditorNotFound("/apps/acacia-editor".into()));
    assert_eq!(missing.tone, NoticeTone::Error);
    assert_eq!(
        missing.text,
        "No editor found at /apps/acacia-editor. Projects cannot be opened."
    );
    assert!(!missing.dismissable);

    let unreadable = editor_problem(&LauncherError::RevealFailed(opener::OpenError::Io(
        std::io::Error::other("bad"),
    )));
    assert_eq!(unreadable.tone, NoticeTone::Warn);
    assert!(unreadable.text.ends_with("Package checks are off."));
    assert!(unreadable.dismissable);
}

#[test]
fn a_missing_projects_folder_offers_to_change_it_until_it_is_back() {
    let notice = root_missing("~/Acacia Projects");
    assert_eq!(notice.text, "Projects folder not found: ~/Acacia Projects");
    assert_eq!(notice.action, Some(NoticeAction::OpenSettings));
    assert_eq!(notice.action.unwrap().label(), "Change");
    assert!(!notice.dismissable);
}

#[test]
fn a_folder_without_a_manifest_is_not_a_project() {
    let folder = tempfile::tempdir().unwrap();
    let error = LauncherError::RevealFailed(opener::OpenError::Io(std::io::Error::other("unused")));

    let notice = import_failed(folder.path(), &error);
    assert_eq!(
        notice.text,
        format!(
            "Not an Acacia project: {} has no .acaprj manifest",
            folder.path().display()
        )
    );

    std::fs::write(folder.path().join("test-project.acaprj"), "broken").unwrap();
    let notice = import_failed(folder.path(), &error);
    assert!(notice.text.starts_with("Couldn't import "), "{}", notice.text);
}

#[test]
fn a_crash_names_the_project_and_offers_its_log() {
    let notice = editor_crashed("demo", "signal 11", Some(PathBuf::from("/logs/demo.log")));
    assert_eq!(notice.tone, NoticeTone::Error);
    assert_eq!(notice.tone.name(), "error");
    assert_eq!(NoticeTone::Warn.name(), "warn");
    assert_eq!(notice.text, "The editor for demo quit unexpectedly (signal 11)");
    assert_eq!(notice.action.as_ref().unwrap().label(), "View log");
    assert_eq!(editor_crashed("demo", "exit code 3", None).action, None);
}
