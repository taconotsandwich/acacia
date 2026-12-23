use super::*;

#[test]
fn a_relative_path_is_normalized_to_forward_slashes_without_dot_parts() {
    assert_eq!(
        normalize_project_relative_path(" ./caches\\test-results/./run ").unwrap(),
        "caches/test-results/run"
    );
    assert_eq!(normalize_project_relative_path("report.json").unwrap(), "report.json");
}

#[test]
fn paths_that_are_not_relative_inside_the_project_are_refused() {
    for path in [
        "",
        "   ",
        ".",
        "/etc/passwd",
        "\\etc\\passwd",
        "../outside.json",
        "reports/../../outside.json",
        "reports\\..\\..\\outside.json",
        "C:/Windows/report.json",
        "C:\\Windows\\report.json",
        "C:",
        "\\\\server\\share\\report.json",
        "//server/share/report.json",
        "reports/line\nbreak.json",
    ] {
        assert!(
            matches!(
                normalize_project_relative_path(path),
                Err(ProjectRelativePathError::NotRelative(_))
            ),
            "{path:?}"
        );
    }
}

#[test]
fn a_writable_file_may_be_nested_and_not_exist_yet() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join("reports")).unwrap();
    let (normalized, file) = writable_project_relative_file(project.path(), "reports/ci/results.json").unwrap();
    assert_eq!(normalized, "reports/ci/results.json");
    assert_eq!(file, project.path().join("reports/ci/results.json"));
    assert!(!file.exists());

    let (_, file) = writable_project_relative_file(project.path(), "new/folder/results.xml").unwrap();
    assert_eq!(file, project.path().join("new/folder/results.xml"));
}

#[test]
fn a_writable_file_refuses_what_is_not_relative() {
    let project = tempfile::tempdir().unwrap();
    let outside = project.path().join("..").join("outside.json");
    for path in ["../outside.json", outside.to_str().unwrap()] {
        assert!(
            matches!(
                writable_project_relative_file(project.path(), path),
                Err(ProjectRelativePathError::NotRelative(_))
            ),
            "{path}"
        );
    }
}

#[test]
fn an_existing_file_must_exist() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("contracts.json"), "{}").unwrap();
    let (normalized, file) = existing_project_relative_file(project.path(), "./contracts.json").unwrap();
    assert_eq!(normalized, "contracts.json");
    assert_eq!(file, project.path().join("contracts.json"));
    assert!(matches!(
        existing_project_relative_file(project.path(), "missing.json"),
        Err(ProjectRelativePathError::Resolve { source, .. }) if source.kind() == std::io::ErrorKind::NotFound
    ));
    assert!(matches!(
        existing_project_relative_file(project.path(), "../contracts.json"),
        Err(ProjectRelativePathError::NotRelative(_))
    ));
}

#[test]
fn a_missing_project_folder_cannot_be_resolved() {
    let parent = tempfile::tempdir().unwrap();
    let project = parent.path().join("missing");
    assert!(matches!(
        writable_project_relative_file(&project, "results.json"),
        Err(ProjectRelativePathError::Resolve { path, .. }) if path == project
    ));
}

#[cfg(unix)]
#[test]
fn a_link_inside_the_project_to_a_folder_outside_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("project");
    let outside = root.path().join("outside");
    std::fs::create_dir(&project).unwrap();
    std::fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, project.join("reports")).unwrap();

    for path in ["reports", "reports/results.json", "reports/new/results.json"] {
        assert!(
            matches!(
                writable_project_relative_file(&project, path),
                Err(ProjectRelativePathError::OutsideProject(normalized)) if normalized == path
            ),
            "{path}"
        );
    }
    assert!(std::fs::read_dir(&outside).unwrap().next().is_none());
}

#[cfg(unix)]
#[test]
fn a_link_inside_the_project_to_a_file_outside_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("project");
    std::fs::create_dir(&project).unwrap();
    let outside = root.path().join("outside.json");
    std::fs::write(&outside, "outside").unwrap();
    std::os::unix::fs::symlink(&outside, project.join("results.json")).unwrap();

    assert!(matches!(
        writable_project_relative_file(&project, "results.json"),
        Err(ProjectRelativePathError::OutsideProject(_))
    ));
    assert!(matches!(
        existing_project_relative_file(&project, "results.json"),
        Err(ProjectRelativePathError::OutsideProject(_))
    ));
    assert_eq!(std::fs::read_to_string(outside).unwrap(), "outside");
}

#[cfg(unix)]
#[test]
fn a_link_that_stays_inside_the_project_is_followed() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join("real")).unwrap();
    std::os::unix::fs::symlink(project.path().join("real"), project.path().join("alias")).unwrap();
    let (_, file) = writable_project_relative_file(project.path(), "alias/results.json").unwrap();
    assert_eq!(file, project.path().join("alias/results.json"));
}
