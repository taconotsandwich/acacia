use super::*;
use acacia_import::watch_notify::event::{CreateKind, Flag, RemoveKind};
use std::time::{Duration, Instant};

fn rename(from: &str, to: &str) -> Event {
    Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
        .add_path(Path::new("/project/assets").join(from))
        .add_path(Path::new("/project/assets").join(to))
}

// The batch alias supplies its concrete event type without an editor dependency.
type DebouncedEvent = <<WatchBatch as IntoIterator>::Item as IntoIterator>::Item;

#[test]
fn delivered_rename_precedes_modification_with_an_older_timestamp() {
    let earlier = Instant::now();
    let later = earlier + Duration::from_millis(1);
    let rename = DebouncedEvent::new(rename("a.gltf", "b.gltf"), later);
    let modified = DebouncedEvent::new(
        Event::new(EventKind::Modify(ModifyKind::Any)).add_path("/project/assets/b.gltf".into()),
        earlier,
    );
    for batches in [
        vec![Ok(vec![rename.clone(), modified.clone()])],
        vec![Ok(vec![rename.clone()]), Ok(vec![modified.clone()])],
    ] {
        let changes = settled_changes(Path::new("/project/assets"), &ProjectIgnore::empty("/project"), batches);
        assert_eq!(
            changes.paths,
            vec![
                ("assets/a.gltf".to_string(), EventState::Removed),
                ("assets/b.gltf".to_string(), EventState::Present),
                ("assets/b.gltf".to_string(), EventState::Present),
            ]
        );
        assert!(!changes.rescan);
    }
}

#[test]
fn sequential_delivered_renames_leave_the_intermediate_path_removed() {
    let now = Instant::now();
    let changes = settled_changes(
        Path::new("/project/assets"),
        &ProjectIgnore::empty("/project"),
        vec![Ok(vec![
            DebouncedEvent::new(rename("a.gltf", "b.gltf"), now),
            DebouncedEvent::new(rename("b.gltf", "c.gltf"), now),
        ])],
    );
    assert_eq!(
        changes.paths,
        vec![
            ("assets/a.gltf".to_string(), EventState::Removed),
            ("assets/b.gltf".to_string(), EventState::Present),
            ("assets/b.gltf".to_string(), EventState::Removed),
            ("assets/c.gltf".to_string(), EventState::Present),
        ]
    );
    assert!(!changes.rescan);
}

#[test]
fn rename_cycle_preserves_delivered_order() {
    let now = Instant::now();
    let changes = settled_changes(
        Path::new("/project/assets"),
        &ProjectIgnore::empty("/project"),
        vec![Ok(vec![
            DebouncedEvent::new(rename("a.gltf", "b.gltf"), now),
            DebouncedEvent::new(rename("b.gltf", "a.gltf"), now),
        ])],
    );
    assert_eq!(
        changes.paths,
        vec![
            ("assets/a.gltf".to_string(), EventState::Removed),
            ("assets/b.gltf".to_string(), EventState::Present),
            ("assets/b.gltf".to_string(), EventState::Removed),
            ("assets/a.gltf".to_string(), EventState::Present),
        ]
    );
}

#[test]
fn root_removal_is_observed_and_requests_reconciliation() {
    let mut changes = SettledChanges::default();
    changes.absorb(
        Path::new("/project/assets"),
        &ProjectIgnore::empty("/project"),
        Event::new(EventKind::Remove(RemoveKind::Folder)).add_path("/project/assets".into()),
    );
    assert!(changes.rescan);
    assert_eq!(changes.paths, vec![("assets".to_string(), EventState::Removed)]);
}

#[test]
fn errors_and_rescan_flags_survive_without_event_paths() {
    let changes = settled_changes(
        Path::new("/project/assets"),
        &ProjectIgnore::empty("/project"),
        vec![
            Err(vec![acacia_import::watch_notify::Error::generic("watch lost")]),
            Ok(Vec::new()),
        ],
    );
    assert!(changes.rescan);
    assert_eq!(changes.errors.len(), 1);
    assert!(changes.errors[0].contains("watch lost"));
    let mut changes = SettledChanges::default();
    changes.absorb(
        Path::new("/project/assets"),
        &ProjectIgnore::empty("/project"),
        Event::new(EventKind::Access(acacia_import::watch_notify::event::AccessKind::Any)).set_flag(Flag::Rescan),
    );
    assert!(changes.rescan);
}

#[test]
fn atomic_save_ignores_scratch_source_and_queues_destination() {
    let mut changes = SettledChanges::default();
    changes.absorb(
        Path::new("/project/assets"),
        &ProjectIgnore::empty("/project"),
        rename(".save.tmp", "hero.gltf"),
    );
    assert_eq!(
        changes.paths,
        vec![("assets/hero.gltf".to_string(), EventState::Present)]
    );
}

#[test]
fn generated_and_outside_paths_do_not_trigger_reconciliation() {
    let mut changes = SettledChanges::default();
    for kind in [EventKind::Any, EventKind::Create(CreateKind::File)] {
        changes.absorb(
            Path::new("/project/assets"),
            &ProjectIgnore::empty("/project"),
            Event::new(kind)
                .add_path("/project/assets/.editor/generated.registry".into())
                .add_path("/outside/hero.gltf".into()),
        );
    }
    assert!(changes.paths.is_empty());
    assert!(!changes.rescan);
}

#[test]
fn newly_arrived_directory_requires_discovery_of_its_contents() {
    let root = tempfile::tempdir().expect("watch root");
    let directory = root.path().join("nested");
    std::fs::create_dir(&directory).expect("create directory");
    let mut changes = SettledChanges::default();
    changes.absorb(
        root.path(),
        &ProjectIgnore::empty("/project"),
        Event::new(EventKind::Create(CreateKind::Folder)).add_path(directory),
    );
    assert!(changes.paths.is_empty());
    assert!(changes.rescan);
}

#[test]
fn malformed_rename_requests_reconciliation() {
    let mut changes = SettledChanges::default();
    changes.absorb(
        Path::new("/project/assets"),
        &ProjectIgnore::empty("/project"),
        Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path("/project/assets/only-one-end.gltf".into()),
    );
    assert!(changes.paths.is_empty());
    assert!(changes.rescan);
}

#[cfg(unix)]
#[test]
fn unsupported_utf8_paths_are_reported_without_colliding_with_valid_keys() {
    use std::os::unix::ffi::OsStringExt;

    let root = Path::new("/project/assets");
    let mut changes = SettledChanges::default();
    for name in [b"bad-\xff.gltf", b"bad-\xfe.gltf"] {
        changes.absorb(
            root,
            &ProjectIgnore::empty("/project"),
            Event::new(EventKind::Create(CreateKind::File))
                .add_path(root.join(std::ffi::OsString::from_vec(name.to_vec()))),
        );
    }
    changes.absorb(
        root,
        &ProjectIgnore::empty("/project"),
        Event::new(EventKind::Create(CreateKind::File)).add_path(root.join("bad-\u{fffd}.gltf")),
    );
    assert_eq!(
        changes.paths,
        vec![("assets/bad-\u{fffd}.gltf".to_string(), EventState::Present)]
    );
    assert!(changes.rescan);
    assert_eq!(changes.errors.len(), 2);
    assert!(
        changes
            .errors
            .iter()
            .all(|error| error.contains("Unsupported non-UTF-8 asset path"))
    );
}

#[cfg(unix)]
#[test]
fn unspecified_events_also_report_unsupported_utf8_paths() {
    use std::os::unix::ffi::OsStringExt;

    let root = Path::new("/project/assets");
    let mut changes = SettledChanges::default();
    changes.absorb(
        root,
        &ProjectIgnore::empty("/project"),
        Event::new(EventKind::Any).add_path(root.join(std::ffi::OsString::from_vec(b"bad-\xff.gltf".to_vec()))),
    );
    assert!(changes.paths.is_empty());
    assert!(changes.rescan);
    assert_eq!(changes.errors.len(), 1);
    assert!(changes.errors[0].contains("Unsupported non-UTF-8 asset path"));
}

#[cfg(unix)]
#[test]
fn unix_backslashes_are_rejected_without_reporting_a_different_resource_path() {
    let root = Path::new("/project/assets");
    for kind in [
        EventKind::Create(CreateKind::File),
        EventKind::Remove(RemoveKind::File),
        EventKind::Any,
    ] {
        let mut changes = SettledChanges::default();
        changes.absorb(
            root,
            &ProjectIgnore::empty("/project"),
            Event::new(kind).add_path(root.join(r"models\hero.gltf")),
        );
        assert!(changes.paths.is_empty());
        assert!(changes.rescan);
        assert_eq!(changes.errors.len(), 1);
        assert!(changes.errors[0].contains("contains a backslash"));

        changes.absorb(
            root,
            &ProjectIgnore::empty("/project"),
            Event::new(EventKind::Create(CreateKind::File)).add_path(root.join("models/hero.gltf")),
        );
        assert_eq!(
            changes.paths,
            vec![("assets/models/hero.gltf".to_string(), EventState::Present)]
        );
    }
}

#[test]
fn nested_acaciaignore_sets_ignore_changed_and_filters_matched_paths() {
    let project = tempfile::tempdir().expect("project");
    let assets = project.path().join("assets");
    std::fs::create_dir_all(assets.join("drafts")).expect("create drafts");
    std::fs::write(assets.join(".acaciaignore"), "scratch.gltf\ndrafts/\n").expect("write ignore");
    let ignore = ProjectIgnore::load(project.path()).expect("load ignore");

    let mut changes = SettledChanges::default();
    changes.absorb(
        &assets,
        &ignore,
        Event::new(EventKind::Create(CreateKind::File))
            .add_path(assets.join("scratch.gltf"))
            .add_path(assets.join("drafts/wip.gltf"))
            .add_path(assets.join("keep.gltf"))
            .add_path(assets.join(".acaciaignore")),
    );
    assert!(changes.ignore_changed);
    assert!(!changes.rescan);
    assert_eq!(
        changes.paths,
        vec![("assets/keep.gltf".to_string(), EventState::Present)]
    );
}
