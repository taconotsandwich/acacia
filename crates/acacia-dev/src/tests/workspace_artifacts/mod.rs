use super::*;

#[test]
fn a_produced_artifact_is_a_nonempty_file_beneath_the_root() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let missing = require_produced(root, "out/library.bin", ArtifactKind::File).unwrap_err();
    assert!(
        missing.starts_with("declared artifact was not produced: "),
        "{missing}"
    );
    std::fs::create_dir(root.join("out")).unwrap();
    let folder = require_produced(root, "out", ArtifactKind::File).unwrap_err();
    assert!(folder.ends_with("is not a file"), "{folder}");
    std::fs::write(root.join("out/library.bin"), b"").unwrap();
    let empty = require_produced(root, "out/library.bin", ArtifactKind::File).unwrap_err();
    assert!(empty.ends_with("is empty"), "{empty}");
    std::fs::write(root.join("out/library.bin"), b"library").unwrap();
    assert_eq!(
        require_produced(root, "out/library.bin", ArtifactKind::File),
        Ok(())
    );
    let escape = require_produced(root, "../library.bin", ArtifactKind::File).unwrap_err();
    assert!(
        escape.contains("must stay beneath the workspace"),
        "{escape}"
    );
}

#[cfg(unix)]
#[test]
fn a_produced_executable_is_executable_and_not_a_symlink() {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let tool = root.join("tool");
    std::fs::write(&tool, b"#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o644)).unwrap();
    let error = require_produced(root, "tool", ArtifactKind::Executable).unwrap_err();
    assert!(error.ends_with("is not executable"), "{error}");
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        require_produced(root, "tool", ArtifactKind::Executable),
        Ok(())
    );
    std::os::unix::fs::symlink(&tool, root.join("link")).unwrap();
    let error = require_produced(root, "link", ArtifactKind::Executable).unwrap_err();
    assert!(error.contains("symbolic link"), "{error}");
}

#[cfg(unix)]
#[test]
fn workspace_artifact_paths_cannot_escape_through_symlinks() {
    let directory = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), directory.path().join("linked")).unwrap();
    let error = require_produced(directory.path(), "linked/tool", ArtifactKind::File).unwrap_err();
    assert!(error.contains("escapes through a symlink"), "{error}");
}

#[test]
fn artifact_declarations_require_canonical_workspace_relative_paths() {
    for (path, expected) in [
        ("", "nonempty"),
        (".", "canonical"),
        ("./target/output.bin", "canonical"),
        ("target/./output.bin", "canonical"),
        ("target//output.bin", "canonical"),
        ("target/output.bin/", "canonical"),
        ("target\\output.bin", "canonical"),
        ("../target/output.bin", "must stay beneath the workspace"),
        ("/target/output.bin", "must stay beneath the workspace"),
    ] {
        let error = validate_workspace_relative_path(path).unwrap_err();
        assert!(error.contains(expected), "{path:?}: {error}");
    }
}

#[test]
fn produced_artifacts_checks_every_named_path() {
    assert_eq!(produced_artifacts(Vec::new()).unwrap_err(), USAGE);
    assert_eq!(produced_artifacts(vec!["Cargo.toml".to_owned()]), Ok(()));
    let error = produced_artifacts(
        ["Cargo.toml", "target/acacia-dev/never-produced.bin"]
            .map(str::to_owned)
            .to_vec(),
    )
    .unwrap_err();
    assert!(
        error.starts_with("declared artifact was not produced: "),
        "{error}"
    );
}
