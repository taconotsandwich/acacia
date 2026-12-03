use super::*;
use acacia_engine_identity::EngineBuildIdentity;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::time::Duration;

#[path = "shared_build/cargo_builds.rs"]
mod cargo_builds;

fn key_of(digit: char) -> String {
    digit.to_string().repeat(64)
}

fn used(cache: &Path, digit: char, age: Duration) {
    let directory = cache.join(key_of(digit));
    std::fs::create_dir_all(&directory).unwrap();
    File::create(directory.join(LAST_USE))
        .unwrap()
        .set_modified(SystemTime::now() - age)
        .unwrap();
}

fn hours(count: u64) -> Duration {
    Duration::from_secs(count * 3600)
}

#[test]
fn selection_keeps_the_newest_build_directories_and_prunes_the_rest() {
    let cache = tempfile::tempdir().unwrap();
    let cache = cache.path();
    for (digit, age) in [('1', 4), ('2', 3), ('3', 2), ('4', 1)] {
        used(cache, digit, hours(age));
    }
    std::fs::create_dir(cache.join(key_of('5'))).unwrap();
    let unrelated = cache.join("not-a-build-key");
    std::fs::create_dir(&unrelated).unwrap();
    #[cfg(unix)]
    let outside = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    {
        std::fs::write(outside.path().join("kept"), "").unwrap();
        std::os::unix::fs::symlink(outside.path(), cache.join(key_of('6'))).unwrap();
    }

    let selected = select(cache, &key_of('1'), None, &|| false).unwrap();

    assert_eq!(selected.path(), cache.join(key_of('1')));
    assert!(last_use(selected.path()) > SystemTime::now() - Duration::from_secs(60));
    for digit in ['1', '3', '4'] {
        assert!(cache.join(key_of(digit)).is_dir(), "{digit} must be kept");
    }
    for digit in ['2', '5'] {
        assert!(!cache.join(key_of(digit)).exists(), "{digit} must be pruned");
    }
    assert!(unrelated.is_dir());
    #[cfg(unix)]
    assert!(outside.path().join("kept").is_file());
}

#[test]
fn a_held_build_directory_blocks_pruning_until_it_drops() {
    let cache = tempfile::tempdir().unwrap();
    let cache = cache.path();
    used(cache, '1', hours(2));
    used(cache, '2', hours(1));
    let first = select(cache, &key_of('3'), None, &|| false).unwrap();
    let second = select(cache, &key_of('4'), None, &|| false).unwrap();
    for digit in ['1', '2', '3', '4'] {
        assert!(
            cache.join(key_of(digit)).is_dir(),
            "{digit} must survive while a build holds the cache"
        );
    }
    drop((first, second));

    let _third = select(cache, &key_of('5'), None, &|| false).unwrap();

    for digit in ['3', '4', '5'] {
        assert!(cache.join(key_of(digit)).is_dir(), "{digit} must be kept");
    }
    for digit in ['1', '2'] {
        assert!(!cache.join(key_of(digit)).exists(), "{digit} must be pruned");
    }
}

#[test]
fn waiting_for_a_pruning_process_honours_the_deadline() {
    let cache = tempfile::tempdir().unwrap();
    let cache = cache.path();
    let pruning = FileLock::lock(open(&cache.join(LOCK)).unwrap()).unwrap();
    let error = select(
        cache,
        &key_of('1'),
        Some(Instant::now() + Duration::from_millis(50)),
        &|| false,
    )
    .err()
    .unwrap();
    assert!(
        matches!(&error, PlayImageBuildError::Process(failure) if failure.kind == ProcessRunErrorKind::Deadline),
        "{error}"
    );
    drop(pruning);
    select(cache, &key_of('1'), None, &|| false).unwrap();
}

#[test]
fn native_build_keys_separate_engine_toolchain_host_and_target() {
    let root = tempfile::tempdir().unwrap();
    let engine = EngineSource {
        root: root.path().to_path_buf(),
        identity: EngineBuildIdentity::new("0.1.0".into(), "a".repeat(40), false).unwrap(),
    };
    let toolchain = Toolchain {
        selection: Some("pinned-toolchain".into()),
        rustc: "compiler build one".into(),
        cargo: "cargo build one".into(),
        host: "x86_64-unknown-linux-gnu".into(),
    };
    let original = key(&engine, &toolchain, None).unwrap();
    assert_eq!(original, key(&engine, &toolchain, Some(&toolchain.host)).unwrap());
    let mut changed = engine.clone();
    changed.identity = EngineBuildIdentity::new("0.1.0".into(), "b".repeat(40), false).unwrap();
    assert_ne!(original, key(&changed, &toolchain, None).unwrap());
    changed.identity = EngineBuildIdentity::new("0.1.0".into(), "a".repeat(40), true).unwrap();
    assert_ne!(original, key(&changed, &toolchain, None).unwrap());
    let other = tempfile::tempdir().unwrap();
    changed = engine.clone();
    changed.root = other.path().to_path_buf();
    assert_ne!(original, key(&changed, &toolchain, None).unwrap());
    for changed in [
        Toolchain {
            selection: Some("another-toolchain".into()),
            ..toolchain.clone()
        },
        Toolchain {
            rustc: "compiler build two".into(),
            ..toolchain.clone()
        },
        Toolchain {
            cargo: "cargo build two".into(),
            ..toolchain.clone()
        },
        Toolchain {
            host: "aarch64-unknown-linux-gnu".into(),
            ..toolchain.clone()
        },
    ] {
        assert_ne!(original, key(&engine, &changed, None).unwrap());
    }
    assert_ne!(
        original,
        key(&engine, &toolchain, Some("aarch64-unknown-linux-gnu")).unwrap()
    );
}

#[test]
fn checkout_build_keys_survive_commits_and_edits() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join(".git")).unwrap();
    let engine = EngineSource {
        root: root.path().to_path_buf(),
        identity: EngineBuildIdentity::new("0.1.0".into(), "a".repeat(40), false).unwrap(),
    };
    let toolchain = Toolchain {
        selection: None,
        rustc: "compiler build one".into(),
        cargo: "cargo build one".into(),
        host: "x86_64-unknown-linux-gnu".into(),
    };
    let original = key(&engine, &toolchain, None).unwrap();
    let mut changed = engine.clone();
    changed.identity = EngineBuildIdentity::new("0.1.0".into(), "b".repeat(40), false).unwrap();
    assert_eq!(original, key(&changed, &toolchain, None).unwrap());
    changed.identity = EngineBuildIdentity::new("0.1.0".into(), "a".repeat(40), true).unwrap();
    assert_eq!(original, key(&changed, &toolchain, None).unwrap());
    let other = tempfile::tempdir().unwrap();
    std::fs::create_dir(other.path().join(".git")).unwrap();
    changed = engine.clone();
    changed.root = other.path().to_path_buf();
    assert_ne!(original, key(&changed, &toolchain, None).unwrap());
}
