use super::*;

#[test]
fn a_produced_artifact_is_a_nonempty_file_beneath_the_root() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let missing = require_produced(root, "out/library.bin", ArtifactKind::File).unwrap_err();
    assert!(matches!(missing, WorkspaceArtifactError::NotProduced(_)));
    assert!(
        missing.to_string().starts_with("declared artifact was not produced: "),
        "{missing}"
    );
    std::fs::create_dir(root.join("out")).unwrap();
    let folder = require_produced(root, "out", ArtifactKind::File).unwrap_err();
    assert!(matches!(
        folder,
        WorkspaceArtifactError::NotProduced(ref inner) if matches!(**inner, WorkspaceArtifactError::NotAFile { .. })
    ));
    std::fs::write(root.join("out/library.bin"), b"").unwrap();
    let empty = require_produced(root, "out/library.bin", ArtifactKind::File).unwrap_err();
    assert!(matches!(
        empty,
        WorkspaceArtifactError::NotProduced(ref inner) if matches!(**inner, WorkspaceArtifactError::EmptyFile { .. })
    ));
    std::fs::write(root.join("out/library.bin"), b"library").unwrap();
    assert!(require_produced(root, "out/library.bin", ArtifactKind::File).is_ok());
    let escape = require_produced(root, "../library.bin", ArtifactKind::File).unwrap_err();
    assert!(matches!(
        escape,
        WorkspaceArtifactError::NotProduced(ref inner)
            if matches!(**inner, WorkspaceArtifactError::OutsideWorkspace { .. })
    ));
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
    assert!(matches!(
        error,
        WorkspaceArtifactError::NotProduced(ref inner)
            if matches!(**inner, WorkspaceArtifactError::NotExecutable { .. })
    ));
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(require_produced(root, "tool", ArtifactKind::Executable).is_ok());
    std::os::unix::fs::symlink(&tool, root.join("link")).unwrap();
    let error = require_produced(root, "link", ArtifactKind::Executable).unwrap_err();
    assert!(matches!(
        error,
        WorkspaceArtifactError::NotProduced(ref inner)
            if matches!(**inner, WorkspaceArtifactError::SymlinkComponent { .. })
    ));
}

#[cfg(unix)]
#[test]
fn workspace_artifact_paths_cannot_escape_through_symlinks() {
    let directory = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), directory.path().join("linked")).unwrap();
    let error = require_produced(directory.path(), "linked/tool", ArtifactKind::File).unwrap_err();
    assert!(matches!(
        error,
        WorkspaceArtifactError::NotProduced(ref inner)
            if matches!(**inner, WorkspaceArtifactError::EscapesViaSymlink { .. })
    ));
}

#[test]
fn artifact_declarations_require_canonical_workspace_relative_paths() {
    for path in ["output.bin", "out/library.bin", "target/debug/acacia.exe"] {
        assert!(validate_workspace_relative_path(path).is_ok(), "{path}");
    }
    for path in [
        "",
        ".",
        "./target/output.bin",
        "target/./output.bin",
        "target//output.bin",
        "target/output.bin/",
        "target\\output.bin",
    ] {
        let error = validate_workspace_relative_path(path).unwrap_err();
        assert!(
            matches!(&error, WorkspaceArtifactError::InvalidRelativePath { path: actual } if actual == path),
            "{path:?}: {error}"
        );
    }
    for path in ["../target/output.bin", "/target/output.bin"] {
        let error = validate_workspace_relative_path(path).unwrap_err();
        assert!(
            matches!(&error, WorkspaceArtifactError::OutsideWorkspace { path: actual } if actual == path),
            "{path:?}: {error}"
        );
    }
}
