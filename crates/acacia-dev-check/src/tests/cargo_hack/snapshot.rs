use super::*;

#[path = "matrix.rs"]
mod matrix;

#[path = "identity.rs"]
mod identity;

fn write(root: &Path, name: &str, contents: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn fixture(masked_error: bool) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), ".gitignore", "target/\n");
    write(
        root.path(),
        "Cargo.toml",
        "[workspace]\nmembers = ['subject', 'dependency']\nresolver = '2'\n",
    );
    write(
        root.path(),
        "dependency/Cargo.toml",
        "[package]\nname = 'dependency'\nversion = '0.1.0'\nedition = '2021'\npublish = false\n[features]\nmask = []\n",
    );
    write(
        root.path(),
        "dependency/src/lib.rs",
        "#[cfg(feature = \"mask\")]\npub fn masked() {}\n",
    );
    write(
        root.path(),
        "subject/Cargo.toml",
        "[package]\nname = 'subject'\nversion = '0.1.0'\nedition = '2021'\npublish = false\n[dependencies]\ndependency = { path = '../dependency' }\n[dev-dependencies]\ndependency = { path = '../dependency', features = ['mask'] }\nitoa = '=1.0.18'\n",
    );
    write(
        root.path(),
        "subject/src/lib.rs",
        if masked_error {
            "pub fn check() { dependency::masked(); }\n"
        } else {
            "pub fn check() {}\n"
        },
    );
    assert!(
        Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(root.path())
            .status()
            .unwrap()
            .success()
    );
    let lock = Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(root.path())
        .output()
        .unwrap();
    assert!(
        lock.status.success(),
        "{}",
        String::from_utf8_lossy(&lock.stderr)
    );
    git_add(root.path(), ".");
    root
}

fn git_add(root: &Path, path: &str) {
    assert!(
        Command::new("git")
            .args(["add", path])
            .current_dir(root)
            .status()
            .unwrap()
            .success()
    );
}

fn snapshot(root: &Path) -> SourceSnapshot {
    SourceSnapshot::prepare(root, Command::output).unwrap()
}

#[test]
fn a_snapshot_copy_preserves_the_source_modification_time() {
    let root = fixture(false);
    let relative = Path::new("subject/src/lib.rs");
    let source = root.path().join(relative);
    let modified = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    fs::OpenOptions::new()
        .write(true)
        .open(&source)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    let expected = fs::metadata(&source).unwrap().modified().unwrap();
    let original_permissions = fs::metadata(&source).unwrap().permissions();
    let mut readonly = original_permissions.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&source, readonly).unwrap();

    let snapshot = snapshot(root.path());
    let copied = fs::metadata(snapshot.source.join(relative)).unwrap();
    assert_eq!(copied.modified().unwrap(), expected);
    assert!(!copied.permissions().readonly());
    assert!(fs::metadata(&source).unwrap().permissions().readonly());
    fs::write(snapshot.source.join(relative), "pub fn rewritten() {}\n").unwrap();
    assert_eq!(fs::read_to_string(&source).unwrap(), "pub fn check() {}\n");
    snapshot.finish(true).unwrap();
    fs::set_permissions(&source, original_permissions).unwrap();
}

#[test]
fn a_snapshot_target_accepts_native_assembly_include_paths() {
    let root = fixture(false);
    let snapshot = snapshot(root.path());
    let include = snapshot.target.join("include");
    fs::create_dir_all(&include).unwrap();
    fs::write(include.join("config.asm"), "%define VALUE 42\n").unwrap();
    let input = snapshot.source.join("probe.asm");
    fs::write(&input, "%include \"config.asm\"\nsection .data\ndw VALUE\n").unwrap();
    let output = Command::new("nasm")
        .current_dir(&snapshot.source)
        .args(["-f", "elf64"])
        .arg(format!("-I{}/", include.display()))
        .arg(input)
        .arg("-o")
        .arg(snapshot.target.join("probe.o"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    snapshot.finish(true).unwrap();
}

fn hack(snapshot: &SourceSnapshot) -> Output {
    let mut command = Command::new("cargo");
    command
        .args([
            "hack",
            "check",
            "-p",
            "subject",
            "--lib",
            "--each-feature",
            "--no-dev-deps",
            "--offline",
            "--verbose",
        ])
        .env("CARGO_BUILD_JOBS", "2")
        .env("CARGO_TERM_VERBOSE", "true");
    snapshot.configure_check(&mut command);
    command.output().unwrap()
}

#[test]
fn actual_no_dev_deps_exposes_a_masked_library_error_without_touching_the_caller() {
    let root = fixture(true);
    crate::cargo_hack::require_version(root.path(), Command::output).unwrap();
    let ordinary = Command::new("cargo")
        .args(["check", "-p", "subject", "--all-targets", "--offline"])
        .current_dir(root.path())
        .env("CARGO_TARGET_DIR", root.path().join("target"))
        .env("CARGO_BUILD_BUILD_DIR", root.path().join("target/build"))
        .env("CARGO_BUILD_JOBS", "2")
        .output()
        .unwrap();
    assert!(
        ordinary.status.success(),
        "{}",
        String::from_utf8_lossy(&ordinary.stderr)
    );
    let manifest = fs::read(root.path().join("subject/Cargo.toml")).unwrap();
    let lock = fs::read(root.path().join("Cargo.lock")).unwrap();
    let snapshot = snapshot(root.path());
    let disposable = snapshot.source.clone();
    let output = hack(&snapshot);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("cannot find function `masked`"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        manifest,
        fs::read(root.path().join("subject/Cargo.toml")).unwrap()
    );
    assert_eq!(lock, fs::read(root.path().join("Cargo.lock")).unwrap());
    snapshot.finish(output.status.success()).unwrap();
    assert!(!disposable.exists());
    assert!(root.path().join(TARGET_DIR).exists());
}

#[test]
fn unpublished_featureless_library_gets_a_real_baseline_and_private_target_directory() {
    let root = fixture(false);
    let dependency_source = root.path().join("dependency/src/lib.rs");
    let mut permissions = fs::metadata(&dependency_source).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&dependency_source, permissions).unwrap();
    let manifest = fs::read_to_string(root.path().join("subject/Cargo.toml")).unwrap();
    write(
        root.path(),
        "subject/Cargo.toml",
        &manifest.replace("[dependencies]\n", "[dependencies]\nitoa = '=1.0.18'\n"),
    );
    let private_target = dunce::canonicalize(root.path()).unwrap().join(TARGET_DIR);
    write(root.path(), "target/ordinary-job", "untouched");
    for iteration in 0..2 {
        let snapshot = snapshot(root.path());
        assert_eq!(snapshot.target, private_target);
        let output = hack(&snapshot);
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{log}");
        assert!(
            log.contains(if iteration == 0 {
                "Checking subject"
            } else {
                "Fresh subject"
            }),
            "{log}"
        );
        assert!(
            log.contains(if iteration == 0 {
                "Checking itoa"
            } else {
                "Fresh itoa"
            }),
            "{log}"
        );
        let disposable = snapshot.source.clone();
        snapshot.finish(true).unwrap();
        assert!(!disposable.exists());
        assert!(private_target.exists());
        assert_eq!(
            fs::read_dir(private_target.join("build/debug/incremental"))
                .unwrap()
                .count(),
            0
        );
        assert!(!root.path().join("target/debug").exists());
        assert_eq!(
            fs::read_to_string(root.path().join("target/ordinary-job")).unwrap(),
            "untouched"
        );
    }
    write(
        root.path(),
        "subject/src/lib.rs",
        "compile_error!(\"changed after cached check\");\n",
    );
    let snapshot = snapshot(root.path());
    let output = hack(&snapshot);
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{log}");
    assert!(log.contains("changed after cached check"), "{log}");
    assert!(log.contains("Fresh itoa"), "{log}");
    snapshot.finish(false).unwrap();
}

#[test]
fn snapshots_of_one_checkout_take_turns_on_one_path_and_copy_dirty_bytes() {
    let root = fixture(false);
    let source = source_path(
        &dunce::canonicalize(env::temp_dir()).unwrap(),
        &dunce::canonicalize(root.path()).unwrap(),
    );
    write(&source, "stale/file", "left by a killed check");
    let first = snapshot(root.path());
    assert_eq!(first.source, source);
    assert!(!source.join("stale").exists());
    write(
        &first.source,
        "subject/Cargo.toml",
        "rewritten by cargo-hack\n",
    );
    assert!(
        fs::read_to_string(root.path().join("subject/Cargo.toml"))
            .unwrap()
            .contains("dev-dependencies")
    );
    let contender = fs::OpenOptions::new()
        .write(true)
        .open(root.path().join(LOCK_FILE))
        .unwrap();
    let Err(acacia_file_lock::TryLockError::WouldBlock(contender)) = FileLock::try_lock(contender)
    else {
        panic!("the first snapshot must hold the feature-coverage lock");
    };
    first.close().unwrap();
    assert!(!source.exists());
    drop(FileLock::try_lock(contender).unwrap());

    write(root.path(), "subject/src/lib.rs", "pub fn changed() {}\n");
    let second = snapshot(root.path());
    assert_eq!(second.source, source);
    assert!(
        fs::read_to_string(second.source.join("subject/Cargo.toml"))
            .unwrap()
            .contains("dev-dependencies")
    );
    assert_eq!(
        fs::read_to_string(second.source.join("subject/src/lib.rs")).unwrap(),
        "pub fn changed() {}\n"
    );
    let other_workspace = fixture(false);
    let other = snapshot(other_workspace.path());
    assert_ne!(second.source, other.source);
    assert_ne!(second.target, other.target);
}

#[test]
fn a_file_included_from_outside_its_package_stays_fresh_across_snapshots() {
    let root = fixture(false);
    write(root.path(), "shared/value.rs", "1\n");
    git_add(root.path(), "shared/value.rs");
    write(
        root.path(),
        "subject/src/lib.rs",
        "pub const VALUE: u32 = include!(\"../../shared/value.rs\");\n",
    );
    // Cargo records the included file by its absolute path inside the copy.
    for round in 0..2 {
        let snapshot = snapshot(root.path());
        let output = hack(&snapshot);
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{log}");
        assert!(
            log.contains(if round == 0 {
                "Checking subject"
            } else {
                "Fresh subject"
            }),
            "{log}"
        );
        snapshot.finish(true).unwrap();
    }
}

#[test]
fn preparation_failure_cleans_up_the_snapshot() {
    let root = fixture(false);
    let mut disposable = None;
    let result = SourceSnapshot::prepare(root.path(), |command| {
        if command.get_program() == "cargo" {
            disposable = command.get_current_dir().map(Path::to_path_buf);
            return Err(io::Error::other("injected metadata failure"));
        }
        command.output()
    });
    assert!(result.is_err());
    assert!(!disposable.unwrap().exists());
}

#[test]
fn successful_checks_cannot_upgrade_the_copied_lockfile() {
    let root = fixture(false);
    let snapshot = snapshot(root.path());
    let disposable = snapshot.source.clone();
    let lock = fs::read_to_string(snapshot.source.join("Cargo.lock")).unwrap();
    write(
        &snapshot.source,
        "Cargo.lock",
        &lock.replace("1.0.18", "1.0.19"),
    );
    assert!(
        snapshot
            .finish(true)
            .unwrap_err()
            .contains("changed locked dependency")
    );
    assert!(!disposable.exists());
}

#[test]
fn successful_checks_cannot_change_a_locked_checksum() {
    let root = fixture(false);
    let snapshot = snapshot(root.path());
    let lock = fs::read_to_string(snapshot.source.join("Cargo.lock")).unwrap();
    let modified = lock
        .lines()
        .map(|line| {
            if line.starts_with("checksum =") {
                "checksum = 'changed'"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    write(&snapshot.source, "Cargo.lock", &modified);
    assert!(
        snapshot
            .finish(true)
            .unwrap_err()
            .contains("changed locked dependency")
    );
}

#[test]
fn absolute_path_dependencies_cannot_escape_into_another_cargo_workspace() {
    let root = fixture(false);
    let external = fixture(false);
    write(
        root.path(),
        "subject/Cargo.toml",
        &format!(
            "[package]\nname = 'subject'\nversion = '0.1.0'\n[dependencies]\ndependency = {{ path = {:?} }}\n",
            external.path().join("dependency").to_str().unwrap()
        ),
    );
    let error = SourceSnapshot::prepare(root.path(), Command::output)
        .err()
        .unwrap();
    assert!(error.contains("escapes disposable source"), "{error}");
}

#[cfg(unix)]
#[test]
fn symlinked_manifests_cannot_reach_the_original_workspace() {
    let root = fixture(false);
    let external = fixture(false);
    fs::remove_file(root.path().join("subject/Cargo.toml")).unwrap();
    std::os::unix::fs::symlink(
        external.path().join("subject/Cargo.toml"),
        root.path().join("subject/Cargo.toml"),
    )
    .unwrap();
    let error = SourceSnapshot::prepare(root.path(), Command::output)
        .err()
        .unwrap();
    assert!(error.contains("source symlink"), "{error}");
}
