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
            RequiredExecutableArtifact::capture(ExecutableRole::EditorUiDriver, non_executable.path.clone()),
            Err(ExecutableArtifactError::NotExecutable { .. })
        ));
    }
}

#[test]
fn validation_detects_replaced_executable_bytes() {
    let fixture = TempExecutable::new(ExecutableRole::ImportWorker, b"first binary");
    let artifact = RequiredExecutableArtifact::capture(ExecutableRole::ImportWorker, fixture.path.clone()).unwrap();
    fs::write(&fixture.path, b"second binary").unwrap();
    assert!(matches!(
        artifact.validate_unchanged(),
        Err(ExecutableArtifactError::Changed { .. })
    ));
}

#[test]
fn validation_detects_identical_bytes_at_a_replaced_file_identity() {
    let fixture = TempExecutable::new(ExecutableRole::ImportWorker, b"same binary");
    let artifact = RequiredExecutableArtifact::capture(ExecutableRole::ImportWorker, fixture.path.clone()).unwrap();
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
    let artifact = RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, fixture.path.clone()).unwrap();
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
        .set_len(MAX_SHIPPED_EXECUTABLE_BYTES + 1)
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
        }) if byte_length == MAX_SHIPPED_EXECUTABLE_BYTES + 1
            && max_byte_length == MAX_SHIPPED_EXECUTABLE_BYTES
    ));
}

#[test]
fn toolchain_identity_reads_a_program_over_the_shipped_cap_under_its_own_bound() {
    let fixture = TempExecutable::new(ExecutableRole::ImportWorker, b"toolchain driver");
    let file = OpenOptions::new().write(true).open(&fixture.path).unwrap();
    // A compiler driver over the shipped cap, as the pinned LLVM clang is.
    file.set_len(MAX_SHIPPED_EXECUTABLE_BYTES + 1).unwrap();
    let identity = ExecutableFileIdentity::capture(fixture.path.clone()).unwrap();
    assert_eq!(identity.byte_length, MAX_SHIPPED_EXECUTABLE_BYTES + 1);
    identity.validate_unchanged().unwrap();

    file.set_len(MAX_TOOLCHAIN_EXECUTABLE_BYTES + 1).unwrap();
    assert_eq!(
        ExecutableFileIdentity::capture(fixture.path.clone()).unwrap_err(),
        format!(
            "executable path `{}` is {} bytes, exceeding the {MAX_TOOLCHAIN_EXECUTABLE_BYTES}-byte limit",
            fixture.path.display(),
            MAX_TOOLCHAIN_EXECUTABLE_BYTES + 1
        )
    );
}

#[test]
fn hosted_copy_binds_retained_bytes_and_detects_mutation() {
    let fixture = TempExecutable::new(ExecutableRole::ImportWorker, b"retained worker");
    let retained = RequiredExecutableArtifact::capture(ExecutableRole::ImportWorker, fixture.path.clone()).unwrap();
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
    let retained = RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, fixture.path.clone()).unwrap();
    let host = fixture.root.join("host");
    let destination = Bundle::prefix(host.clone()).tool(acacia_paths::install::Tool::Cli);
    fs::create_dir_all(destination.parent().unwrap()).unwrap();
    fs::write(&destination, b"existing").unwrap();

    assert!(matches!(
        retained.copy_into(&host),
        Err(ExecutableArtifactError::HostIsolation {
            source: super::error::ExecutableHostError::DestinationExists { .. },
            ..
        })
    ));
    assert_eq!(fs::read(&destination).unwrap(), b"existing");
}

#[cfg(unix)]
#[test]
fn hosted_copy_refuses_a_preexisting_dangling_symlink_destination() {
    use std::os::unix::fs::symlink;

    let fixture = TempExecutable::new(ExecutableRole::EditorUiDriver, b"retained driver");
    let retained = RequiredExecutableArtifact::capture(ExecutableRole::EditorUiDriver, fixture.path.clone()).unwrap();
    let host = fixture.root.join("host");
    let bin = host.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let destination = bin.join(ExecutableRole::EditorUiDriver.file_name());
    symlink(fixture.root.join("missing-symlink-target"), &destination).unwrap();

    assert!(matches!(
        retained.copy_into(&host),
        Err(ExecutableArtifactError::HostIsolation {
            source: super::error::ExecutableHostError::DestinationExists { .. },
            ..
        })
    ));
    assert!(fs::symlink_metadata(destination).unwrap().file_type().is_symlink());
}

#[cfg(unix)]
#[test]
fn hosted_copy_rejects_a_symlinked_host_directory_before_escape() {
    use std::os::unix::fs::symlink;

    let fixture = TempExecutable::new(ExecutableRole::ImportWorker, b"retained worker");
    let retained = RequiredExecutableArtifact::capture(ExecutableRole::ImportWorker, fixture.path.clone()).unwrap();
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
    assert!(!real_host.join("bin").exists());
}

#[test]
fn hosted_copy_requires_an_absolute_canonical_directory() {
    let fixture = TempExecutable::new(ExecutableRole::AcaciaCli, b"retained cli");
    let retained = RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, fixture.path.clone()).unwrap();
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
    assert!(!host.join("bin").exists());
}

#[cfg(unix)]
#[test]
fn hosted_copy_uses_retained_directory_after_host_path_replacement() {
    let fixture = TempExecutable::new(ExecutableRole::ImportWorker, b"retained worker");
    let mut source = capture_executable(fixture.path.clone(), MAX_SHIPPED_EXECUTABLE_BYTES).unwrap();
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
    assert!(!displaced_host.join(ExecutableRole::ImportWorker.file_name()).exists());
}

#[cfg(unix)]
#[test]
fn rollback_never_unlinks_a_replacement_destination() {
    let fixture = TempExecutable::new(ExecutableRole::AcaciaCli, b"retained cli");
    let mut source = capture_executable(fixture.path.clone(), MAX_SHIPPED_EXECUTABLE_BYTES).unwrap();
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
        let expected = locations::repository_fixture_directory(role).map(|directory| {
            let joined = root.join(directory);
            joined.canonicalize().unwrap_or(joined).join(role.file_name())
        });
        assert_eq!(unset.path(role), expected.as_deref(), "{role:?}");
    }

    let configured = ExecutableLocations::read(|name| {
        (name == ExecutableRole::AcaciaCli.environment_variable()).then(|| "/configured/acacia".into())
    });
    assert_eq!(
        configured.path(ExecutableRole::AcaciaCli),
        Some(Path::new("/configured/acacia"))
    );
}

#[test]
fn checkout_fixtures_are_where_the_recipes_point_each_role() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/fixture-env.json");
    let bindings: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for (fixture_name, bindings) in bindings.as_object().expect("fixture binding groups") {
        for (variable, value) in bindings.as_object().expect("fixture environment bindings") {
            let Some(role) = ExecutableRole::ALL
                .into_iter()
                .find(|role| role.environment_variable() == variable)
            else {
                continue;
            };
            let Some(fixture) = locations::repository_fixture_directory(role) else {
                continue;
            };
            // The shared bindings use logical paths without a platform executable suffix.
            let filename = role.file_name();
            let filename = filename.strip_suffix(std::env::consts::EXE_SUFFIX).unwrap();
            let expected = format!("{fixture}/{filename}");
            assert_eq!(value.as_str(), Some(expected.as_str()), "{fixture_name}: {variable}");
            assert!(
                seen.insert(role.environment_variable()),
                "duplicate shared binding for {variable}"
            );
        }
    }
    for role in ExecutableRole::ALL {
        if locations::repository_fixture_directory(role).is_some() {
            assert!(
                seen.contains(role.environment_variable()),
                "no shared fixture binding sets {}",
                role.environment_variable()
            );
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn hosted_copy_preserves_bundle_layout_for_shared_libraries() {
    use std::process::Command;

    use acacia_paths::install::{Bundle, INSTALL_IDENTITY_FILE, Tool};

    let fixture = TempExecutable::new(ExecutableRole::AcaciaCli, b"placeholder");
    let source_bundle = Bundle::prefix(fixture.root.join("source-bundle"));
    let source_bin = source_bundle.tool(Tool::Cli);
    let source_libs = source_bundle.native_libs_dir();
    let source_resources = source_bundle.resources_dir();
    fs::create_dir_all(source_bin.parent().unwrap()).unwrap();
    fs::create_dir_all(&source_libs).unwrap();
    fs::create_dir_all(&source_resources).unwrap();
    fs::write(source_resources.join(INSTALL_IDENTITY_FILE), b"{}").unwrap();

    let lib_src = fixture.root.join("dep.c");
    fs::write(&lib_src, b"int acacia_test_dep(void) { return 42; }\n").unwrap();
    let lib_so = source_libs.join("libacacia_test_dep.so");
    let lib_status = Command::new("cc")
        .args(["-shared", "-fPIC", "-Wl,-soname,libacacia_test_dep.so"])
        .arg(&lib_src)
        .arg("-o")
        .arg(&lib_so)
        .status()
        .unwrap();
    assert!(lib_status.success());

    let main_src = fixture.root.join("main.c");
    fs::write(
        &main_src,
        b"int acacia_test_dep(void); int main(void) { return acacia_test_dep() == 42 ? 0 : 1; }\n",
    )
    .unwrap();
    let main_status = Command::new("cc")
        .arg(&main_src)
        .arg("-L")
        .arg(&source_libs)
        .arg("-lacacia_test_dep")
        .arg("-Wl,-rpath,$ORIGIN/../lib")
        .arg("-o")
        .arg(&source_bin)
        .status()
        .unwrap();
    assert!(main_status.success());

    let retained =
        RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, source_bin.canonicalize().unwrap()).unwrap();
    let host_root = fixture.root.join("host");
    fs::create_dir(&host_root).unwrap();
    let hosted = retained.copy_into(&host_root).unwrap();

    let output = Command::new(hosted.canonical_path()).env_clear().output().unwrap();
    assert!(
        output.status.success(),
        "hosted executable failed: status={}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let expected_bundle = Bundle::prefix(host_root);
    assert_eq!(hosted.canonical_path(), expected_bundle.tool(Tool::Cli));
    assert!(
        expected_bundle
            .native_libs_dir()
            .join("libacacia_test_dep.so")
            .is_file()
    );
}

#[cfg(target_os = "linux")]
#[test]
fn hosted_copy_stages_transitive_libs_from_licensed_prefixes_and_shares_lib_dir() {
    use std::process::Command;

    use acacia_paths::install::{Bundle, Tool};

    let fixture = TempExecutable::new(ExecutableRole::AcaciaCli, b"placeholder");
    let licensed_prefix = fixture.root.join("native-prefix");
    let licensed_lib = licensed_prefix.join("lib");
    fs::create_dir_all(&licensed_lib).unwrap();
    fs::create_dir_all(licensed_prefix.join("share/licenses")).unwrap();
    let unlicensed_lib = fixture.root.join("system-like/lib");
    fs::create_dir_all(&unlicensed_lib).unwrap();

    let inner_src = fixture.root.join("inner.c");
    fs::write(&inner_src, b"int acacia_inner_dep(void) { return 21; }\n").unwrap();
    let inner_real = licensed_lib.join("libacacia_inner_dep.so.1.0");
    let inner_soname = licensed_lib.join("libacacia_inner_dep.so.1");
    assert!(
        Command::new("cc")
            .args(["-shared", "-fPIC", "-Wl,-soname,libacacia_inner_dep.so.1"])
            .arg(&inner_src)
            .arg("-o")
            .arg(&inner_real)
            .status()
            .unwrap()
            .success()
    );
    std::os::unix::fs::symlink("libacacia_inner_dep.so.1.0", &inner_soname).unwrap();
    std::os::unix::fs::symlink("libacacia_inner_dep.so.1", licensed_lib.join("libacacia_inner_dep.so")).unwrap();

    let outer_src = fixture.root.join("outer.c");
    fs::write(
        &outer_src,
        b"int acacia_inner_dep(void); int acacia_outer_dep(void) { return acacia_inner_dep() * 2; }\n",
    )
    .unwrap();
    let outer_soname = licensed_lib.join("libacacia_outer_dep.so.1");
    assert!(
        Command::new("cc")
            .args([
                "-shared",
                "-fPIC",
                "-Wl,-soname,libacacia_outer_dep.so.1",
                "-Wl,--enable-new-dtags,-rpath,$ORIGIN",
            ])
            .arg(&outer_src)
            .arg("-L")
            .arg(&licensed_lib)
            .arg("-lacacia_inner_dep")
            .arg("-o")
            .arg(&outer_soname)
            .status()
            .unwrap()
            .success()
    );
    std::os::unix::fs::symlink("libacacia_outer_dep.so.1", licensed_lib.join("libacacia_outer_dep.so")).unwrap();

    let main_src = fixture.root.join("main.c");
    fs::write(
        &main_src,
        b"int acacia_outer_dep(void); int main(void) { return acacia_outer_dep() == 42 ? 0 : 1; }\n",
    )
    .unwrap();
    let source_dir = fixture.root.join("source");
    fs::create_dir_all(&source_dir).unwrap();
    let cli_bin = source_dir.join(ExecutableRole::AcaciaCli.file_name());
    let worker_bin = source_dir.join(ExecutableRole::ImportWorker.file_name());
    for bin in [&cli_bin, &worker_bin] {
        assert!(
            Command::new("cc")
                .arg(&main_src)
                .arg("-L")
                .arg(&licensed_lib)
                .arg("-lacacia_outer_dep")
                .arg("-Wl,-rpath,$ORIGIN/../lib")
                .arg("-o")
                .arg(bin)
                .status()
                .unwrap()
                .success()
        );
    }

    let joined_paths = std::env::join_paths([&unlicensed_lib, &licensed_lib]).unwrap();
    let search_dirs = super::executable_search_dirs(&cli_bin, Some(joined_paths.as_os_str()));
    assert_eq!(search_dirs, vec![licensed_lib]);

    let retained_cli =
        RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, cli_bin.canonicalize().unwrap()).unwrap();
    let retained_worker =
        RequiredExecutableArtifact::capture(ExecutableRole::ImportWorker, worker_bin.canonicalize().unwrap()).unwrap();
    let host_root = fixture.root.join("host");
    fs::create_dir(&host_root).unwrap();

    let hosted_cli = retained_cli
        .copy_into_with_search_dirs(&host_root, &search_dirs)
        .unwrap();
    let hosted_worker = retained_worker
        .copy_into_with_search_dirs(&host_root, &search_dirs)
        .unwrap();

    let bundle = Bundle::prefix(host_root);
    assert_eq!(hosted_cli.canonical_path(), bundle.tool(Tool::Cli));
    assert_eq!(hosted_worker.canonical_path(), bundle.tool(Tool::ImportWorker));
    let staged_outer = bundle.native_libs_dir().join("libacacia_outer_dep.so.1");
    let staged_inner = bundle.native_libs_dir().join("libacacia_inner_dep.so.1");
    assert!(staged_outer.is_file());
    assert!(staged_inner.is_file());
    assert!(!fs::symlink_metadata(&staged_inner).unwrap().file_type().is_symlink());

    for hosted in [hosted_cli.canonical_path(), hosted_worker.canonical_path()] {
        let output = Command::new(hosted).env_clear().output().unwrap();
        assert!(
            output.status.success(),
            "staged {} failed: status={}, stderr={}",
            hosted.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[cfg(unix)]
#[test]
fn hosted_copy_rejects_symlinked_bin_subdirectory() {
    use std::os::unix::fs::symlink;

    let fixture = TempExecutable::new(ExecutableRole::AcaciaCli, b"retained cli");
    let retained = RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, fixture.path.clone()).unwrap();
    let host = fixture.root.join("host");
    let outside = fixture.root.join("outside");
    fs::create_dir(&host).unwrap();
    fs::create_dir(&outside).unwrap();
    symlink(&outside, host.join("bin")).unwrap();

    assert!(matches!(
        retained.copy_into(&host),
        Err(ExecutableArtifactError::HostIsolation {
            source: super::error::ExecutableHostError::DirectorySymlink { .. },
            ..
        })
    ));
    assert!(!outside.join(ExecutableRole::AcaciaCli.file_name()).exists());
}

#[cfg(unix)]
#[test]
fn repository_fixture_resolves_symlinked_fixture_directory_for_capture() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    struct TempTree(PathBuf);
    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let base = TempTree(std::env::temp_dir().join(format!(
        "acacia-fixture-dir-test-{}-{}",
        std::process::id(),
        NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
    )));
    let held_root = base.0.join("held");
    let checkout_root = base.0.join("checkout");
    let held_cli = held_root.join("target/acacia-dev/acceptance-cli");
    let held_debug = held_cli.join("debug");
    fs::create_dir_all(&held_debug).unwrap();
    let binary = held_debug.join(ExecutableRole::AcaciaCli.file_name());
    fs::write(&binary, b"held cli").unwrap();
    let mut permissions = binary.metadata().unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&binary, permissions).unwrap();

    fs::create_dir_all(checkout_root.join("target/acacia-dev")).unwrap();
    symlink(&held_cli, checkout_root.join("target/acacia-dev/acceptance-cli")).unwrap();

    let resolved = locations::repository_fixture_in(&checkout_root, ExecutableRole::AcaciaCli).unwrap();
    let expected = held_debug
        .canonicalize()
        .unwrap()
        .join(ExecutableRole::AcaciaCli.file_name());
    assert_eq!(resolved, expected);
    let captured = RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, resolved).unwrap();
    assert_eq!(captured.canonical_path(), expected);
}

#[test]
fn repository_fixture_keeps_joined_path_when_fixture_directory_is_missing() {
    let missing_root = std::env::temp_dir().join(format!(
        "acacia-missing-fixture-root-{}-{}",
        std::process::id(),
        NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
    ));
    let expected_dir = missing_root.join(locations::repository_fixture_directory(ExecutableRole::AcaciaCli).unwrap());
    let expected = expected_dir.join(ExecutableRole::AcaciaCli.file_name());
    assert_eq!(
        locations::repository_fixture_in(&missing_root, ExecutableRole::AcaciaCli).as_ref(),
        Some(&expected)
    );
    assert!(matches!(
        RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, expected),
        Err(ExecutableArtifactError::Resolve {
            role: ExecutableRole::AcaciaCli,
            ..
        })
    ));
    assert!(locations::repository_fixture_in(&missing_root, ExecutableRole::Dotnet).is_none());
}

#[cfg(unix)]
#[test]
fn stable_metadata_rejects_modified_timestamp_changes() {
    use std::time::{Duration, SystemTime};

    let fixture = TempExecutable::new(ExecutableRole::AcaciaCli, b"retained cli");
    let before = fs::metadata(&fixture.path).unwrap();
    let shifted = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let target_time = if before.modified().ok() == Some(shifted) {
        shifted + Duration::from_secs(60)
    } else {
        shifted
    };
    OpenOptions::new()
        .write(true)
        .open(&fixture.path)
        .unwrap()
        .set_modified(target_time)
        .unwrap();
    let after = fs::metadata(&fixture.path).unwrap();

    assert!(!super::capture::stable_metadata(&before, &after));
}

#[cfg(unix)]
#[test]
fn hosted_copy_executes_cleanly_under_concurrent_process_spawns() {
    use std::{
        process::Command,
        sync::{
            Arc, Barrier,
            atomic::{AtomicBool, Ordering},
        },
        thread,
    };

    let mut script = b"#!/bin/sh\nexit 0\n".to_vec();
    script.resize(4 * 1024 * 1024, b'\n');
    let fixture = TempExecutable::new(ExecutableRole::WasmBindgen, &script);
    let retained = RequiredExecutableArtifact::capture(ExecutableRole::WasmBindgen, fixture.path.clone()).unwrap();

    let spawner_count = 4;
    let start = Arc::new(Barrier::new(spawner_count + 1));
    let done = Arc::new(AtomicBool::new(false));
    let spawners: Vec<_> = (0..spawner_count)
        .map(|_| {
            let start = Arc::clone(&start);
            let done = Arc::clone(&done);
            thread::spawn(move || {
                start.wait();
                while !done.load(Ordering::Acquire) {
                    let status = Command::new("/bin/sh").args(["-c", ":"]).env_clear().status().unwrap();
                    assert!(status.success());
                }
            })
        })
        .collect();

    start.wait();
    let copy_result = (0..16).try_for_each(|index| -> Result<(), String> {
        let host = fixture.root.join(format!("host-{index}"));
        fs::create_dir(&host).map_err(|error| error.to_string())?;
        let hosted = retained.copy_into(&host).map_err(|error| error.to_string())?;
        let status = Command::new(hosted.canonical_path())
            .env_clear()
            .status()
            .map_err(|error| format!("spawn hosted copy {index}: {error}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("hosted copy {index} exited with {status}"))
        }
    });
    done.store(true, Ordering::Release);
    for spawner in spawners {
        spawner.join().unwrap();
    }
    copy_result.unwrap();
}

#[test]
fn copy_file_create_new_unlinks_destination_when_stream_exceeds_bound() {
    let fixture = TempExecutable::new(ExecutableRole::AcaciaCli, b"oversized payload");
    let mut source = capture_executable(fixture.path.clone(), MAX_SHIPPED_EXECUTABLE_BYTES).unwrap();
    source.max_byte_length = 4;
    let host = fixture.root.join("host");
    fs::create_dir(&host).unwrap();
    let destination = host.join(ExecutableRole::AcaciaCli.file_name());
    let prepared = prepare_host_destination(&host, &destination).unwrap();

    let error = match copy_file_create_new(&mut source, prepared) {
        Ok(_) => panic!("copy over max_byte_length must fail"),
        Err(error) => error,
    };
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert!(!destination.exists());
}
