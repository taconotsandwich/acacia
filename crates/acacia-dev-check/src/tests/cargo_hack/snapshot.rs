use std::env;

use super::*;

#[path = "matrix.rs"]
mod matrix;

#[path = "identity.rs"]
mod identity;

#[path = "refresh.rs"]
mod refresh;

fn write(root: &Path, name: &str, contents: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

/// A throwaway checkout and the temporary root its source copies go under,
/// both in one temporary directory. A copy outlives its snapshot by design,
/// keyed by the checkout's path, which no later run reuses; under the
/// fixture's own root it goes with the fixture.
struct Fixture {
    _directory: tempfile::TempDir,
    checkout: PathBuf,
    copies: PathBuf,
}

impl Fixture {
    fn path(&self) -> &Path {
        &self.checkout
    }

    fn copies(&self) -> &Path {
        &self.copies
    }
}

fn fixture(masked_error: bool) -> Fixture {
    let directory = tempfile::tempdir().unwrap();
    let checkout = directory.path().join("checkout");
    let copies = directory.path().join("copies");
    fs::create_dir(&checkout).unwrap();
    fs::create_dir(&copies).unwrap();
    let root = Fixture {
        _directory: directory,
        checkout,
        copies,
    };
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
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .status()
            .unwrap()
            .success()
    );
    let lock = Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(root.path())
        .output()
        .unwrap();
    assert!(lock.status.success(), "{}", String::from_utf8_lossy(&lock.stderr));
    git_add(root.path(), ".");
    root
}

fn git_add(root: &Path, path: &str) {
    assert!(
        Command::new("git")
            .args(["add", path])
            .current_dir(root)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .status()
            .unwrap()
            .success()
    );
}

fn snapshot(root: &Fixture) -> SourceSnapshot {
    SourceSnapshot::prepare(root.path(), root.copies(), 1, Command::output).unwrap()
}

/// The source copies in `temporary` whose owner record names `caller`.
fn copies_owned_by(temporary: &Path, caller: &Path) -> Vec<PathBuf> {
    fs::read_dir(temporary)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("acacia-feature-coverage-")
        })
        .map(|entry| entry.path())
        .filter(|copy| {
            fs::read(copy.join(OWNER_FILE)).is_ok_and(|owner| owner == caller.as_os_str().as_encoded_bytes())
        })
        .collect()
}

#[test]
fn snapshot_paths_keep_the_default_and_suffix_each_lane() {
    let caller = Path::new("abc");
    let temporary = Path::new("tmp");
    let source = "acacia-feature-coverage-ba7816bf8f01cfea";
    assert_eq!(
        target_path(caller, None),
        caller.join("target/acacia-dev/feature-coverage")
    );
    assert_eq!(
        lock_path(caller, None),
        caller.join("target/acacia-dev/feature-coverage.lock")
    );
    assert_eq!(source_path(temporary, caller, None), temporary.join(source));
    for lane in 0..4 {
        assert_eq!(
            target_path(caller, Some(lane)),
            caller.join(format!("target/acacia-dev/feature-coverage-{lane}"))
        );
        assert_eq!(
            lock_path(caller, Some(lane)),
            caller.join(format!("target/acacia-dev/feature-coverage-{lane}.lock"))
        );
        assert_eq!(
            source_path(temporary, caller, Some(lane)),
            temporary.join(format!("{source}-{lane}"))
        );
    }
}

#[test]
fn lane_snapshots_lock_their_own_cache_and_reuse_their_copy_path() {
    let root = fixture(false);
    let caller = dunce::canonicalize(root.path()).unwrap();
    let temporary = dunce::canonicalize(root.copies()).unwrap();
    for _ in 0..2 {
        let first = SourceSnapshot::prepare(root.path(), root.copies(), 2, Command::output).unwrap();
        let second = SourceSnapshot::prepare(root.path(), root.copies(), 2, Command::output).unwrap();
        for (lane, snapshot) in [first, second].into_iter().enumerate() {
            assert_eq!(snapshot.target, target_path(&caller, Some(lane)));
            assert_eq!(snapshot.source, source_path(&temporary, &caller, Some(lane)));
            let contender = fs::OpenOptions::new()
                .write(true)
                .open(lock_path(&caller, Some(lane)))
                .unwrap();
            assert!(matches!(
                FileLock::try_lock(contender),
                Err(acacia_file_lock::TryLockError::WouldBlock(_))
            ));
            let mut command = Command::new("cargo");
            snapshot.configure_check(&mut command);
            assert!(
                command
                    .get_envs()
                    .any(|(name, value)| { name == "CARGO_TARGET_DIR" && value == Some(snapshot.target.as_os_str()) })
            );
            let source = snapshot.source.clone();
            drop(snapshot);
            assert!(source.is_dir());
        }
    }
    assert!(!caller.join(LOCK_FILE).exists());
    assert_eq!(copies_owned_by(&temporary, &caller).len(), 2);
    drop(root);
    let left = copies_owned_by(&dunce::canonicalize(env::temp_dir()).unwrap(), &caller);
    assert!(left.is_empty(), "a fixture's lane copies outlived it: {left:?}");
}

/// A copy kept for the checkout's next snapshot, even one a failed
/// preparation leaves, stays under the root the checkout names, so a
/// throwaway checkout leaves none in the shared temporary directory.
#[test]
fn a_throwaway_checkout_leaves_no_source_copy_behind() {
    let root = fixture(false);
    let caller = dunce::canonicalize(root.path()).unwrap();
    let copies = dunce::canonicalize(root.copies()).unwrap();
    let kept = snapshot(&root);
    assert!(kept.source.starts_with(&copies), "{}", kept.source.display());
    kept.finish(true).unwrap();
    let failed = SourceSnapshot::prepare(root.path(), root.copies(), 1, |command| {
        if command.get_program() == "cargo" {
            return Err(io::Error::other("injected metadata failure"));
        }
        command.output()
    });
    assert!(failed.is_err());
    assert_eq!(copies_owned_by(&copies, &caller).len(), 1);
    drop(root);
    let left = copies_owned_by(&dunce::canonicalize(env::temp_dir()).unwrap(), &caller);
    assert!(
        left.is_empty(),
        "a throwaway checkout left source copies behind: {left:?}"
    );
}

/// The copies of a checkout that is gone, every lane's, go with the next
/// snapshot under the same root. A live checkout's copy, a copy still being
/// created and anything that is not a copy stay.
#[test]
fn a_snapshot_removes_the_copies_of_a_checkout_that_is_gone() {
    let root = fixture(false);
    let copies = dunce::canonicalize(root.copies()).unwrap();
    let gone = copies.join("removed-worktree");
    let live = copies.join("live-worktree");
    fs::create_dir(&live).unwrap();
    let copy = |name: &str, owner: Option<&Path>| {
        let source = copies.join(name);
        write(&source, "Cargo.toml", "[workspace]\n");
        match owner {
            Some(owner) => fs::write(source.join(OWNER_FILE), owner.as_os_str().as_encoded_bytes()).unwrap(),
            None => fs::write(source.join(REFRESH_MARKER), b"").unwrap(),
        }
        source
    };
    let orphans = [
        copy("acacia-feature-coverage-0000000000000000", Some(&gone)),
        copy("acacia-feature-coverage-0000000000000000-3", Some(&gone)),
    ];
    let kept = [
        copy("acacia-feature-coverage-1111111111111111", Some(&live)),
        copy("acacia-feature-coverage-2222222222222222", None),
        copy("unrelated-folder", Some(&gone)),
    ];

    let snapshot = snapshot(&root);
    for orphan in &orphans {
        assert!(!orphan.exists(), "{} outlived its checkout", orphan.display());
    }
    for kept in &kept {
        assert!(kept.join("Cargo.toml").is_file(), "{} was removed", kept.display());
    }
    assert!(snapshot.source.join(OWNER_FILE).is_file());
}

#[test]
fn lane_claim_skips_a_busy_lane_and_reuses_it_once_released() {
    let root = tempfile::tempdir().unwrap();
    let (lane, first) = claim_lane(root.path(), 2).unwrap();
    assert_eq!(lane, Some(0));
    let (lane, _second) = claim_lane(root.path(), 2).unwrap();
    assert_eq!(lane, Some(1));
    drop(first);
    let (lane, _third) = claim_lane(root.path(), 2).unwrap();
    assert_eq!(lane, Some(0));
}

#[test]
fn lane_claim_reports_lock_errors_instead_of_skipping_the_lane() {
    let root = tempfile::tempdir().unwrap();
    let (_, _first) = claim_lane(root.path(), 3).unwrap();
    let broken = lock_path(root.path(), Some(1));
    fs::create_dir(&broken).unwrap();
    let error = claim_lane(root.path(), 3).unwrap_err();
    assert!(error.contains(&format!("lock {}:", broken.display())), "{error}");
}

#[test]
fn snapshots_include_intent_to_add_files_and_refresh_tracked_deletions() {
    let root = fixture(false);
    write(root.path(), "subject/src/new.rs", "pub fn added() {}\n");
    assert!(
        Command::new("git")
            .args(["add", "--intent-to-add", "subject/src/new.rs"])
            .current_dir(root.path())
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .status()
            .unwrap()
            .success()
    );
    write(root.path(), "untracked.rs", "not a snapshot input\n");
    write(root.path(), "vendor/.repos/pack", "not a snapshot input\n");
    let first = snapshot(&root);
    assert_eq!(
        fs::read_to_string(first.source.join("subject/src/new.rs")).unwrap(),
        "pub fn added() {}\n"
    );
    assert!(!first.source.join("untracked.rs").exists());
    assert!(!first.source.join("vendor/.repos").exists());
    assert!(!first.source.join(".git").exists());
    let source = first.source.clone();
    drop(first);

    fs::remove_file(root.path().join("subject/src/new.rs")).unwrap();
    let second = snapshot(&root);
    assert_eq!(second.source, source);
    assert!(!second.source.join("subject/src/new.rs").exists());
    assert!(!second.source.join("untracked.rs").exists());
    assert!(!second.source.join("vendor/.repos").exists());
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

    let snapshot = snapshot(&root);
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
    let snapshot = snapshot(&root);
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
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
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
        .output()
        .unwrap();
    assert!(
        ordinary.status.success(),
        "{}",
        String::from_utf8_lossy(&ordinary.stderr)
    );
    let manifest = fs::read(root.path().join("subject/Cargo.toml")).unwrap();
    let lock = fs::read(root.path().join("Cargo.lock")).unwrap();
    let snapshot = snapshot(&root);
    let source = snapshot.source.clone();
    let output = hack(&snapshot);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("cannot find function `masked`"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(manifest, fs::read(root.path().join("subject/Cargo.toml")).unwrap());
    assert_eq!(lock, fs::read(root.path().join("Cargo.lock")).unwrap());
    snapshot.finish(output.status.success()).unwrap();
    assert!(source.is_dir());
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
        let snapshot = snapshot(&root);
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
            log.contains(if iteration == 0 { "Checking itoa" } else { "Fresh itoa" }),
            "{log}"
        );
        let source = snapshot.source.clone();
        snapshot.finish(true).unwrap();
        assert!(source.is_dir());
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
    let snapshot = snapshot(&root);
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
        &dunce::canonicalize(root.copies()).unwrap(),
        &dunce::canonicalize(root.path()).unwrap(),
        None,
    );
    write(&source, "stale/file", "left by a killed check");
    let first = snapshot(&root);
    assert_eq!(first.source, source);
    assert!(!source.join("stale").exists());
    write(&first.source, "subject/Cargo.toml", "rewritten by cargo-hack\n");
    assert!(
        fs::read_to_string(root.path().join("subject/Cargo.toml"))
            .unwrap()
            .contains("dev-dependencies")
    );
    let contender = fs::OpenOptions::new()
        .write(true)
        .open(root.path().join(LOCK_FILE))
        .unwrap();
    let Err(acacia_file_lock::TryLockError::WouldBlock(contender)) = FileLock::try_lock(contender) else {
        panic!("the first snapshot must hold the feature-coverage lock");
    };
    drop(first);
    assert!(source.is_dir());
    drop(FileLock::try_lock(contender).unwrap());

    write(root.path(), "subject/src/lib.rs", "pub fn changed() {}\n");
    let second = snapshot(&root);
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
    let other = snapshot(&other_workspace);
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
        let snapshot = snapshot(&root);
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
fn preparation_failure_keeps_the_copy_and_releases_the_lane() {
    let root = fixture(false);
    let mut source = None;
    let result = SourceSnapshot::prepare(root.path(), root.copies(), 1, |command| {
        if command.get_program() == "cargo" {
            source = command.get_current_dir().map(Path::to_path_buf);
            return Err(io::Error::other("injected metadata failure"));
        }
        command.output()
    });
    assert!(result.is_err());
    let source = source.unwrap();
    assert!(source.is_dir());
    let next = snapshot(&root);
    assert_eq!(next.source, source);
}

#[test]
fn successful_checks_cannot_upgrade_the_copied_lockfile() {
    let root = fixture(false);
    let snapshot = snapshot(&root);
    let source = snapshot.source.clone();
    let lock = fs::read_to_string(snapshot.source.join("Cargo.lock")).unwrap();
    write(&snapshot.source, "Cargo.lock", &lock.replace("1.0.18", "1.0.19"));
    assert!(snapshot.finish(true).unwrap_err().contains("changed locked dependency"));
    assert!(source.is_dir());
}

#[test]
fn successful_checks_cannot_change_a_locked_checksum() {
    let root = fixture(false);
    let snapshot = snapshot(&root);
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
    assert!(snapshot.finish(true).unwrap_err().contains("changed locked dependency"));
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
    let error = SourceSnapshot::prepare(root.path(), root.copies(), 1, Command::output)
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
    let error = SourceSnapshot::prepare(root.path(), root.copies(), 1, Command::output)
        .err()
        .unwrap();
    assert!(error.contains("source symlink"), "{error}");
}
