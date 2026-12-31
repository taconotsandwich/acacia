use std::fs::{self, File};
use std::sync::atomic::Ordering;

use super::*;
use crate::test_dir::TestDir;

const HOUR: Duration = Duration::from_secs(3600);

fn project() -> TestDir {
    let project = TestDir::new("acacia-source-hashes-");
    fs::create_dir(project.join("assets")).unwrap();
    project
}

/// Hashes an hour from now, when every file just written has settled.
fn hashes_later() -> SourceHashes {
    let hashes = SourceHashes::default();
    set_now(&hashes, SystemTime::now() + HOUR);
    hashes
}

/// What a new process starts with: only the project's file.
fn next_run(project: &Path) -> SourceHashes {
    let hashes = hashes_later();
    hashes.load(project);
    hashes
}

fn set_now(hashes: &SourceHashes, now: SystemTime) {
    *hashes.now.lock().unwrap() = Some(now);
}

fn set_modified(path: &Path, modified: SystemTime) {
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
}

fn modified(path: &Path) -> SystemTime {
    path.metadata().unwrap().modified().unwrap()
}

/// The hash of `assets/<name>` and how many bytes were hashed to answer.
fn hash(hashes: &SourceHashes, project: &Path, name: &str) -> (Sha256Digest, u64) {
    let before = hashes.hashed_bytes.load(Ordering::Relaxed);
    let key = AssetKey::project(format!("assets/{name}")).unwrap();
    let digest = hashes.hash(&key, &project.join("assets").join(name)).unwrap();
    (digest, hashes.hashed_bytes.load(Ordering::Relaxed) - before)
}

/// The kept paths, as the next run reads them.
fn kept(project: &Path) -> Vec<String> {
    next_run(project).state().sources.keys().cloned().collect()
}

#[test]
fn an_unchanged_source_is_hashed_once_in_this_run_and_not_in_the_next() {
    let project = project();
    fs::write(project.join("assets/a.txt"), "first").unwrap();
    let digest = hash_bytes(b"first");

    let hashes = hashes_later();
    hashes.load(&project);
    assert_eq!(hash(&hashes, &project, "a.txt"), (digest.clone(), 5));
    assert_eq!(hash(&hashes, &project, "a.txt"), (digest.clone(), 0));
    hashes.save(&project);

    assert_eq!(hash(&next_run(&project), &project, "a.txt"), (digest, 0));
}

#[test]
fn a_touched_source_is_hashed_once_more() {
    let project = project();
    let path = project.join("assets/a.txt");
    fs::write(&path, "first").unwrap();
    let hashes = hashes_later();
    let (digest, _) = hash(&hashes, &project, "a.txt");

    set_modified(&path, SystemTime::now() - HOUR);
    assert_eq!(hash(&hashes, &project, "a.txt"), (digest.clone(), 5));
    assert_eq!(hash(&hashes, &project, "a.txt"), (digest, 0));
}

#[test]
fn a_source_written_within_the_clock_resolution_is_always_hashed() {
    let project = project();
    let path = project.join("assets/a.txt");
    let written = SystemTime::now();
    let hashes = SourceHashes::default();
    set_now(&hashes, written + Duration::from_secs(1));
    fs::write(&path, "first").unwrap();
    set_modified(&path, written);
    assert_eq!(hash(&hashes, &project, "a.txt"), (hash_bytes(b"first"), 5));

    // The same size and, as on a coarse clock, the same time.
    fs::write(&path, "other").unwrap();
    set_modified(&path, written);
    assert_eq!(hash(&hashes, &project, "a.txt"), (hash_bytes(b"other"), 5));
    assert!(hashes.state().sources.is_empty(), "nothing vouches for it yet");

    // The change time is the real clock's, so step well past both.
    set_now(&hashes, written + HOUR);
    assert_eq!(hash(&hashes, &project, "a.txt"), (hash_bytes(b"other"), 5));
    assert_eq!(hash(&hashes, &project, "a.txt"), (hash_bytes(b"other"), 0));
}

/// An old modification time given to a file just written, as a copy that
/// keeps times does, leaves the change time to say it is recent.
#[cfg(unix)]
#[test]
fn a_source_changed_within_the_clock_resolution_is_always_hashed_whatever_its_modification_time() {
    let project = project();
    let path = project.join("assets/a.txt");
    fs::write(&path, "first").unwrap();
    set_modified(&path, SystemTime::now() - HOUR);
    let hashes = SourceHashes::default();
    set_now(&hashes, SystemTime::now() + Duration::from_secs(1));
    assert_eq!(hash(&hashes, &project, "a.txt"), (hash_bytes(b"first"), 5));
    assert_eq!(hash(&hashes, &project, "a.txt"), (hash_bytes(b"first"), 5));
}

/// Only the change time tells this edit, so a platform without one misses it.
#[cfg(unix)]
#[test]
fn an_edit_of_the_same_size_that_restores_the_modification_time_is_hashed() {
    let project = project();
    let path = project.join("assets/a.txt");
    fs::write(&path, "first").unwrap();
    let hashes = hashes_later();
    hash(&hashes, &project, "a.txt");
    hashes.save(&project);

    let (time, before) = (modified(&path), change_of(&path.metadata().unwrap()));
    // The real clock may not have ticked since the first write.
    while change_of(&path.metadata().unwrap()) == before {
        fs::write(&path, "other").unwrap();
        set_modified(&path, time);
    }

    let other = hash_bytes(b"other");
    assert_eq!(hash(&hashes, &project, "a.txt"), (other.clone(), 5));
    assert_eq!(hash(&next_run(&project), &project, "a.txt"), (other, 5));
}

/// Without a change time or an inode, such a file passes for the one it
/// replaced.
#[cfg(unix)]
#[test]
fn a_file_of_the_same_size_and_time_moved_into_place_is_hashed() {
    let project = project();
    let path = project.join("assets/a.txt");
    fs::write(&path, "first").unwrap();
    fs::write(project.join("incoming"), "other").unwrap();
    set_modified(&project.join("incoming"), modified(&path));
    let hashes = hashes_later();
    hash(&hashes, &project, "a.txt");

    fs::rename(project.join("incoming"), &path).unwrap();
    assert_eq!(hash(&hashes, &project, "a.txt"), (hash_bytes(b"other"), 5));
}

#[test]
fn a_source_replaced_by_an_older_file_is_hashed() {
    let project = project();
    let path = project.join("assets/a.txt");
    fs::write(&path, "first").unwrap();
    let hashes = hashes_later();
    hash(&hashes, &project, "a.txt");

    fs::write(project.join("checkout"), "other").unwrap();
    set_modified(&project.join("checkout"), modified(&path) - 24 * HOUR);
    fs::rename(project.join("checkout"), &path).unwrap();
    assert_eq!(hash(&hashes, &project, "a.txt"), (hash_bytes(b"other"), 5));
}

#[test]
fn a_renamed_source_is_hashed_at_its_new_path_and_dropped_at_the_old() {
    let project = project();
    fs::write(project.join("assets/a.txt"), "first").unwrap();
    let hashes = hashes_later();
    let (digest, _) = hash(&hashes, &project, "a.txt");
    hashes.save(&project);
    assert_eq!(kept(&project), ["assets/a.txt"]);

    fs::rename(project.join("assets/a.txt"), project.join("assets/b.txt")).unwrap();
    assert_eq!(hash(&hashes, &project, "b.txt"), (digest, 5));
    hashes.save(&project);
    assert_eq!(kept(&project), ["assets/b.txt"]);
}

#[test]
fn a_forgotten_source_is_dropped_from_the_file() {
    let project = project();
    for name in ["a.txt", "b.txt"] {
        fs::write(project.join("assets").join(name), "first").unwrap();
    }
    let hashes = hashes_later();
    hash(&hashes, &project, "a.txt");
    hash(&hashes, &project, "b.txt");
    hashes.save(&project);

    hashes.forget(&AssetKey::project("assets/a.txt").unwrap());
    hashes.save(&project);
    assert_eq!(kept(&project), ["assets/b.txt"]);
}

#[test]
fn a_clock_set_back_never_vouches_for_an_edit() {
    let project = project();
    let path = project.join("assets/a.txt");
    fs::write(&path, "first").unwrap();
    let hashes = hashes_later();
    hash(&hashes, &project, "a.txt");

    // The clock now runs a day behind the file it wrote before.
    let set_back = SystemTime::now() - 24 * HOUR;
    set_now(&hashes, set_back);
    assert_eq!(hash(&hashes, &project, "a.txt"), (hash_bytes(b"first"), 5));

    fs::write(&path, "other").unwrap();
    set_modified(&path, set_back);
    assert_eq!(hash(&hashes, &project, "a.txt"), (hash_bytes(b"other"), 5));
    set_now(&hashes, SystemTime::now() + HOUR);
    assert_eq!(hash(&hashes, &project, "a.txt"), (hash_bytes(b"other"), 5));
}

#[test]
fn a_file_that_is_not_as_this_project_wrote_it_only_costs_the_hashing() {
    let project = project();
    fs::write(project.join("assets/a.txt"), "first").unwrap();
    let digest = hash_bytes(b"first");
    let hashes = hashes_later();
    hash(&hashes, &project, "a.txt");
    hashes.save(&project);
    let file = file_path(&project);
    let good = fs::read_to_string(&file).unwrap();
    let body = good.split_once('\n').unwrap().1;
    let sealed = |body: String| format!("{}\n{body}", hash_bytes(body.as_bytes()));
    assert_eq!(good, sealed(body.to_owned()));

    // One digit of the source's hash, which still reads as a hash.
    let flipped = if digest.as_str().starts_with('0') { "1" } else { "0" };
    let other_digest = format!("{flipped}{}", &digest.as_str()[1..]);
    let damaged = [
        String::new(),
        "not a cache".to_owned(),
        good[..good.len() / 2].to_owned(),
        good.replace(digest.as_str(), &other_digest),
        sealed("{}".to_owned()),
        sealed(body.replace("\"version\":0", "\"version\":1")),
        sealed(body.replace(&acacia_paths::project_path_key(&project), "another project")),
    ];
    for text in damaged {
        assert_ne!(text, good);
        fs::write(&file, &text).unwrap();
        assert_eq!(
            hash(&next_run(&project), &project, "a.txt"),
            (digest.clone(), 5),
            "{text}"
        );
    }
    fs::write(&file, [0xff, 0xfe, 0]).unwrap();
    assert_eq!(hash(&next_run(&project), &project, "a.txt"), (digest.clone(), 5));
    fs::remove_file(&file).unwrap();
    assert_eq!(hash(&next_run(&project), &project, "a.txt"), (digest.clone(), 5));

    fs::write(&file, good).unwrap();
    assert_eq!(hash(&next_run(&project), &project, "a.txt"), (digest, 0));
}

#[test]
fn a_file_that_cannot_be_written_fails_nothing() {
    let project = project();
    fs::write(project.join("assets/a.txt"), "first").unwrap();
    fs::write(project.join("caches"), "in the way").unwrap();
    let hashes = hashes_later();
    hash(&hashes, &project, "a.txt");
    hashes.save(&project);
    assert_eq!(hash(&hashes, &project, "a.txt").1, 0);

    fs::remove_file(project.join("caches")).unwrap();
    hashes.save(&project);
    assert_eq!(kept(&project), ["assets/a.txt"], "the next save tries again");
}

#[test]
fn two_services_on_one_project_take_over_each_others_hashes() {
    let project = project();
    for name in ["a.txt", "b.txt"] {
        fs::write(project.join("assets").join(name), "first").unwrap();
    }
    let [one, two] = [hashes_later(), hashes_later()];
    let turn = |hashes: &SourceHashes, name| {
        hashes.load(&project);
        let (_, bytes) = hash(hashes, &project, name);
        hashes.save(&project);
        bytes
    };
    assert_eq!(turn(&one, "a.txt"), 5);
    assert_eq!(turn(&two, "b.txt"), 5);
    assert_eq!(turn(&two, "a.txt"), 0);
    assert_eq!(turn(&one, "b.txt"), 0);
    assert_eq!(kept(&project), ["assets/a.txt", "assets/b.txt"]);
}

/// The import write lock orders the services. Even without it, a reader sees
/// one whole file or another.
#[test]
fn a_file_is_replaced_whole_while_others_read_it() {
    let project = project();
    fs::write(project.join("assets/a.txt"), "first").unwrap();
    let first = hashes_later();
    hash(&first, &project, "a.txt");
    first.save(&project);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                let hashes = next_run(&project);
                for _ in 0..20 {
                    hashes.state().unsaved = true;
                    hashes.save(&project);
                    assert_eq!(kept(&project), ["assets/a.txt"]);
                }
            });
        }
    });
}
