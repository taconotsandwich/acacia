use std::{
    fs::{self, OpenOptions},
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct TempExecutable {
    root: PathBuf,
    path: PathBuf,
}

impl TempExecutable {
    fn new(role: ExecutableRole, bytes: &[u8]) -> Self {
        let root = std::env::temp_dir().join(format!(
            "acacia-required-executable-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let path = root.join(role.file_name());
        fs::write(&path, bytes).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            let mut permissions = path.metadata().unwrap().permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&path, permissions).unwrap();
        }
        Self { root, path }
    }
}

impl Drop for TempExecutable {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn capture_binds_exact_canonical_executable_bytes() {
    for role in [
        ExecutableRole::AcaciaCli,
        ExecutableRole::AcceptanceTest,
        ExecutableRole::ImportWorker,
        ExecutableRole::EditorUiDriver,
        ExecutableRole::WasmBindgen,
        ExecutableRole::TargetDeviceRunner,
    ] {
        let fixture = TempExecutable::new(role, b"reviewed executable bytes");
        let artifact = RequiredExecutableArtifact::capture(role, fixture.path.clone()).unwrap();
        assert_eq!(artifact.canonical_path(), fixture.path);
        assert_eq!(artifact.sha256(), &hash_bytes(b"reviewed executable bytes"));
        assert_eq!(artifact.byte_length(), 25);
        artifact.validate_unchanged().unwrap();
    }
}

#[test]
fn capture_rejects_relative_wrong_name_directory_and_non_executable_inputs() {
    assert!(matches!(
        RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, PathBuf::from("acacia")),
        Err(ExecutableArtifactError::NotAbsolute { .. })
    ));

    let fixture = TempExecutable::new(ExecutableRole::AcaciaCli, b"binary");
    let wrong_name = fixture.root.join("renamed");
    fs::rename(&fixture.path, &wrong_name).unwrap();
    assert!(matches!(
        RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, wrong_name),
        Err(ExecutableArtifactError::WrongFileName { .. })
    ));

    let directory = TempExecutable::new(ExecutableRole::ImportWorker, b"binary");
    fs::remove_file(&directory.path).unwrap();
    fs::create_dir(&directory.path).unwrap();
    assert!(matches!(
        RequiredExecutableArtifact::capture(ExecutableRole::ImportWorker, directory.path.clone()),
        Err(ExecutableArtifactError::NotRegularFile { .. })
    ));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let non_executable = TempExecutable::new(ExecutableRole::EditorUiDriver, b"binary");
        let mut permissions = non_executable.path.metadata().unwrap().permissions();
        permissions.set_mode(0o644);
        fs::set_permissions(&non_executable.path, permissions).unwrap();
        assert!(matches!(
            RequiredExecutableArtifact::capture(
                ExecutableRole::EditorUiDriver,
                non_executable.path.clone()
            ),
            Err(ExecutableArtifactError::NotExecutable { .. })
        ));
    }
}

#[test]
fn validation_detects_replaced_executable_bytes() {
    let fixture = TempExecutable::new(ExecutableRole::ImportWorker, b"first binary");
    let artifact =
        RequiredExecutableArtifact::capture(ExecutableRole::ImportWorker, fixture.path.clone())
            .unwrap();
    fs::write(&fixture.path, b"second binary").unwrap();
    assert!(matches!(
        artifact.validate_unchanged(),
        Err(ExecutableArtifactError::Changed { .. })
    ));
}

#[test]
fn validation_detects_identical_bytes_at_a_replaced_file_identity() {
    let fixture = TempExecutable::new(ExecutableRole::ImportWorker, b"same binary");
    let artifact =
        RequiredExecutableArtifact::capture(ExecutableRole::ImportWorker, fixture.path.clone())
            .unwrap();
    let displaced = fixture.root.join("displaced-worker");
    fs::rename(&fixture.path, &displaced).unwrap();
    fs::write(&fixture.path, b"same binary").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        fs::set_permissions(&fixture.path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    assert!(matches!(
        artifact.validate_unchanged(),
        Err(ExecutableArtifactError::Changed { .. })
    ));
}

#[cfg(unix)]
#[test]
fn validation_detects_executable_permission_mutation() {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = TempExecutable::new(ExecutableRole::AcaciaCli, b"permission-bound binary");
    let artifact =
        RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, fixture.path.clone())
            .unwrap();
    fs::set_permissions(&fixture.path, fs::Permissions::from_mode(0o700)).unwrap();

    assert!(matches!(
        artifact.validate_unchanged(),
        Err(ExecutableArtifactError::Changed { .. })
    ));
}

#[test]
fn capture_rejects_a_sparse_executable_over_the_hard_limit() {
    let fixture = TempExecutable::new(ExecutableRole::EditorUiDriver, b"small");
    OpenOptions::new()
        .write(true)
        .open(&fixture.path)
        .unwrap()
        .set_len(MAX_EXECUTABLE_BYTES + 1)
        .unwrap();

    assert!(matches!(
        RequiredExecutableArtifact::capture(
            ExecutableRole::EditorUiDriver,
            fixture.path.clone()
        ),
        Err(ExecutableArtifactError::TooLarge {
            byte_length,
            max_byte_length,
            ..
        }) if byte_length == MAX_EXECUTABLE_BYTES + 1
            && max_byte_length == MAX_EXECUTABLE_BYTES
    ));
}

#[test]
fn hosted_copy_binds_retained_bytes_and_detects_mutation() {
    let fixture = TempExecutable::new(ExecutableRole::ImportWorker, b"retained worker");
    let retained =
        RequiredExecutableArtifact::capture(ExecutableRole::ImportWorker, fixture.path.clone())
            .unwrap();
    let host = fixture.root.join("host");
    fs::create_dir(&host).unwrap();
    let hosted = retained.copy_into(&host).unwrap();
    hosted.validate_unchanged(&retained).unwrap();

    fs::write(hosted.canonical_path(), b"mutated worker").unwrap();
    assert!(matches!(
        hosted.validate_unchanged(&retained),
        Err(ExecutableArtifactError::Changed { .. })
    ));
}

#[test]
fn hosted_copy_refuses_a_preexisting_destination() {
    let fixture = TempExecutable::new(ExecutableRole::AcaciaCli, b"retained cli");
    let retained =
        RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, fixture.path.clone())
            .unwrap();
    let host = fixture.root.join("host");
    fs::create_dir(&host).unwrap();
    fs::write(
        host.join(ExecutableRole::AcaciaCli.file_name()),
        b"existing",
    )
    .unwrap();

    assert!(matches!(
        retained.copy_into(&host),
        Err(ExecutableArtifactError::HostIsolation {
            source: super::error::ExecutableHostError::DestinationExists { .. },
            ..
        })
    ));
    assert_eq!(
        fs::read(host.join(ExecutableRole::AcaciaCli.file_name())).unwrap(),
        b"existing"
    );
}

#[cfg(unix)]
#[test]
fn hosted_copy_refuses_a_preexisting_dangling_symlink_destination() {
    use std::os::unix::fs::symlink;

    let fixture = TempExecutable::new(ExecutableRole::EditorUiDriver, b"retained driver");
    let retained =
        RequiredExecutableArtifact::capture(ExecutableRole::EditorUiDriver, fixture.path.clone())
            .unwrap();
    let host = fixture.root.join("host");
    fs::create_dir(&host).unwrap();
    let destination = host.join(ExecutableRole::EditorUiDriver.file_name());
    symlink(fixture.root.join("missing-symlink-target"), &destination).unwrap();

    assert!(matches!(
        retained.copy_into(&host),
        Err(ExecutableArtifactError::HostIsolation {
            source: super::error::ExecutableHostError::DestinationExists { .. },
            ..
        })
    ));
    assert!(
        fs::symlink_metadata(destination)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[cfg(unix)]
#[test]
fn hosted_copy_rejects_a_symlinked_host_directory_before_escape() {
    use std::os::unix::fs::symlink;

    let fixture = TempExecutable::new(ExecutableRole::ImportWorker, b"retained worker");
    let retained =
        RequiredExecutableArtifact::capture(ExecutableRole::ImportWorker, fixture.path.clone())
            .unwrap();
    let real_host = fixture.root.join("real-host");
    let linked_host = fixture.root.join("linked-host");
    fs::create_dir(&real_host).unwrap();
    symlink(&real_host, &linked_host).unwrap();

    assert!(matches!(
        retained.copy_into(&linked_host),
        Err(ExecutableArtifactError::HostIsolation {
            source: super::error::ExecutableHostError::DirectorySymlink { .. },
            ..
        })
    ));
    assert!(
        !real_host
            .join(ExecutableRole::ImportWorker.file_name())
            .exists()
    );
}

#[test]
fn hosted_copy_requires_an_absolute_canonical_directory() {
    let fixture = TempExecutable::new(ExecutableRole::AcaciaCli, b"retained cli");
    let retained =
        RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, fixture.path.clone())
            .unwrap();
    assert!(matches!(
        retained.copy_into(Path::new("relative-host")),
        Err(ExecutableArtifactError::HostIsolation {
            source: super::error::ExecutableHostError::DirectoryNotAbsolute { .. },
            ..
        })
    ));

    let host = fixture.root.join("host");
    let nested = host.join("nested");
    fs::create_dir_all(&nested).unwrap();
    let noncanonical = nested.join("..");
    assert!(matches!(
        retained.copy_into(&noncanonical),
        Err(ExecutableArtifactError::HostIsolation {
            source: super::error::ExecutableHostError::DirectoryNotCanonical { .. },
            ..
        })
    ));
    assert!(!host.join(ExecutableRole::AcaciaCli.file_name()).exists());
}

#[cfg(unix)]
#[test]
fn hosted_copy_uses_retained_directory_after_host_path_replacement() {
    let fixture = TempExecutable::new(ExecutableRole::ImportWorker, b"retained worker");
    let mut source = capture_executable(fixture.path.clone()).unwrap();
    let host = fixture.root.join("host");
    let displaced_host = fixture.root.join("displaced-host");
    fs::create_dir(&host).unwrap();
    let destination = host.join(ExecutableRole::ImportWorker.file_name());
    let prepared = prepare_host_destination(&host, &destination).unwrap();

    fs::rename(&host, &displaced_host).unwrap();
    fs::create_dir(&host).unwrap();
    fs::write(&destination, b"replacement sentinel").unwrap();
    let pending = copy_file_create_new(&mut source, prepared).unwrap();
    assert!(matches!(
        validate_hosted_path(&pending.prepared, &pending.hosted),
        Err(super::error::ExecutableHostError::DirectoryChanged { .. })
    ));
    drop(pending);

    assert_eq!(fs::read(&destination).unwrap(), b"replacement sentinel");
    assert!(
        !displaced_host
            .join(ExecutableRole::ImportWorker.file_name())
            .exists()
    );
}

#[cfg(unix)]
#[test]
fn rollback_never_unlinks_a_replacement_destination() {
    let fixture = TempExecutable::new(ExecutableRole::AcaciaCli, b"retained cli");
    let mut source = capture_executable(fixture.path.clone()).unwrap();
    let host = fixture.root.join("host");
    fs::create_dir(&host).unwrap();
    let destination = host.join(ExecutableRole::AcaciaCli.file_name());
    let prepared = prepare_host_destination(&host, &destination).unwrap();
    let pending = copy_file_create_new(&mut source, prepared).unwrap();
    let displaced_copy = host.join("displaced-created-copy");

    fs::rename(&destination, &displaced_copy).unwrap();
    fs::write(&destination, b"replacement sentinel").unwrap();
    drop(pending);

    assert_eq!(fs::read(&destination).unwrap(), b"replacement sentinel");
    assert_eq!(fs::read(&displaced_copy).unwrap(), b"retained cli");
}

#[test]
fn generic_hosted_executable_identity_detects_changed_copy() {
    let fixture = TempExecutable::new(ExecutableRole::ImportWorker, b"retained test binary");
    let retained = ExecutableFileIdentity::capture(fixture.path.clone()).unwrap();
    let hosted_path = fixture.root.join("hosted-test-binary");
    let hosted = retained.copy_into(&hosted_path).unwrap();
    hosted.validate_same_bytes(&retained).unwrap();
    hosted.validate_unchanged().unwrap();

    fs::write(&hosted_path, b"changed test binary").unwrap();
    assert!(hosted.validate_unchanged().is_err());
    let changed = ExecutableFileIdentity::capture(hosted_path).unwrap();
    assert!(changed.validate_same_bytes(&retained).is_err());
}

#[test]
fn unset_roles_read_the_checkout_fixture_and_configured_roles_win() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let unset = ExecutableLocations::read(|_| None);
    for role in ExecutableRole::ALL {
        let expected = locations::repository_fixture_directory(role)
            .map(|directory| root.join(directory).join(role.file_name()));
        assert_eq!(unset.path(role), expected.as_deref(), "{role:?}");
    }

    let configured = ExecutableLocations::read(|name| {
        (name == ExecutableRole::AcaciaCli.environment_variable())
            .then(|| "/configured/acacia".into())
    });
    assert_eq!(
        configured.path(ExecutableRole::AcaciaCli),
        Some(Path::new("/configured/acacia"))
    );
}

#[test]
fn checkout_fixtures_are_where_the_recipes_point_each_role() {
    // The recipes set `[env("<variable>", justfile_directory() / "<path>")]`;
    // every one naming a fixture role must point where the lib tests look.
    let mut pending = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just")];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if path.extension().is_none_or(|extension| extension != "just") {
                continue;
            }
            for line in fs::read_to_string(&path).unwrap().lines() {
                let Some((variable, value)) = line
                    .trim()
                    .strip_prefix("[env(\"")
                    .and_then(|rest| rest.split_once("\", justfile_directory() / \""))
                else {
                    continue;
                };
                let Some(role) = ExecutableRole::ALL
                    .into_iter()
                    .find(|role| role.environment_variable() == variable)
                else {
                    continue;
                };
                let Some(fixture) = locations::repository_fixture_directory(role) else {
                    continue;
                };
                assert_eq!(
                    value.strip_suffix("\")]"),
                    Some(format!("{fixture}/{}", role.file_name()).as_str()),
                    "{}: {variable}",
                    path.display()
                );
                seen.insert(role.environment_variable());
            }
        }
    }
    for role in ExecutableRole::ALL {
        if locations::repository_fixture_directory(role).is_some() {
            assert!(
                seen.contains(role.environment_variable()),
                "no recipe sets {}",
                role.environment_variable()
            );
        }
    }
}
