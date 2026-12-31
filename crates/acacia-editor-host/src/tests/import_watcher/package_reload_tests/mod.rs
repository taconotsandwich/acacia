use super::*;

use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use acacia_editor::state::ConsoleLevel;

use super::test_support::fixture_project_import_service;

fn manifest_reads() -> u64 {
    MANIFEST_READS.with(std::cell::Cell::get)
}

/// Give `path` the modification time of a file last written `ago`.
fn written_ago(path: &Path, ago: Duration) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .expect("open manifest")
        .set_modified(SystemTime::now() - ago)
        .expect("backdate manifest");
}

/// Tick until no import is queued and no import or dependency index refresh
/// is running, which skip the manifest check.
fn settle(watcher: &mut ImportWatcher, session: &mut EditorSession) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while watcher.in_flight.is_some()
        || watcher.dependency_index_retry_in_flight
        || watcher.pending_imports.has_pending()
    {
        assert!(Instant::now() < deadline, "the watcher never went idle");
        watcher.tick(session, Instant::now());
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// How many times thirty idle ticks read the manifest.
fn reads_over_idle_ticks(watcher: &mut ImportWatcher, session: &mut EditorSession) -> u64 {
    settle(watcher, session);
    let reads = manifest_reads();
    for _ in 0..30 {
        watcher.tick(session, Instant::now());
        assert!(
            watcher.in_flight.is_none(),
            "an import started while the ticks were counted"
        );
    }
    manifest_reads() - reads
}

#[test]
fn idle_ticks_read_the_package_manifest_only_once_it_changed() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().expect("create project temp dir");
    let root = project.path().join("idle");
    EditorSession::create_project(&root, None).expect("create project");
    let (mut session, _) = EditorSession::open_project(&root, None).expect("open project");
    // A manifest written within the file clock's resolution is read on every
    // tick until it settles. This one was written a minute ago.
    let manifest_path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&root)).unwrap();
    written_ago(&manifest_path, Duration::from_secs(60));
    let mut watcher = build_import_watcher(&session).expect("watch the project");

    assert_eq!(
        reads_over_idle_ticks(&mut watcher, &mut session),
        0,
        "idle ticks read a manifest that did not change"
    );

    let mut manifest = std::fs::read_to_string(&manifest_path).expect("read manifest");
    manifest.push_str("\n# edited by hand\n");
    std::fs::write(&manifest_path, manifest).expect("edit manifest");
    written_ago(&manifest_path, Duration::from_secs(30));
    watcher.note_manifest_changed();
    assert_eq!(
        reads_over_idle_ticks(&mut watcher, &mut session),
        1,
        "idle ticks read a changed manifest other than once"
    );
    watcher.shutdown();
}

#[test]
fn a_manifest_that_fails_to_reload_tells_the_session_once() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().expect("create project temp dir");
    let root = project.path().join("broken");
    EditorSession::create_project(&root, None).expect("create project");
    let (mut session, _) = EditorSession::open_project(&root, None).expect("open project");
    let manifest_path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&root)).unwrap();
    written_ago(&manifest_path, Duration::from_secs(60));
    let mut watcher = build_import_watcher(&session).expect("watch the project");
    settle(&mut watcher, &mut session);
    assert!(session.snapshot().asset_importers.is_ok());

    let mut manifest = std::fs::read_to_string(&manifest_path).expect("read manifest");
    manifest.push_str("\n[assets.labels]\nwalking = [\"not-a-uuid\"]\n");
    std::fs::write(&manifest_path, manifest).expect("edit manifest");
    written_ago(&manifest_path, Duration::from_secs(30));
    watcher.note_manifest_changed();

    let update = watcher.tick(&mut session, Instant::now());
    assert!(
        update.refresh_hints.contains(&EditorRefreshHint::Assets),
        "the session lists the importers that went: {:?}",
        update.refresh_hints
    );
    assert!(session.snapshot().asset_importers.is_err());
    let console = session.snapshot().console_entries;
    let entry = console.last().expect("the failure reaches the console");
    assert_eq!(entry.level, ConsoleLevel::Error);
    assert!(entry.message.contains("assets.labels.walking"), "{entry:?}");

    let update = watcher.tick(&mut session, Instant::now());
    assert!(
        !update.refresh_hints.contains(&EditorRefreshHint::Assets),
        "the same manifest reports nothing new"
    );
    watcher.shutdown();
}

#[test]
fn failed_package_manifest_reload_is_observed_once_and_recovers() {
    let project = tempfile::tempdir().expect("create project temp dir");
    let project_dir = project.path();
    std::fs::create_dir(project_dir.join("assets")).expect("create assets directory");
    let manifest_path = project_dir.join("watcher-reload.acaprj");
    let initial = b"[project]\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = []\n";
    std::fs::write(&manifest_path, initial).expect("write initial manifest");
    let service = fixture_project_import_service(project_dir);
    let mut observed = PackageManifest::read(project_dir).expect("read initial manifest");

    let invalid = b"[project\nname = \"broken\"\n".to_vec();
    std::fs::write(&manifest_path, &invalid).expect("write invalid manifest");
    let change = package_manifest_change(project_dir, &mut observed)
        .expect("read invalid manifest")
        .expect("invalid bytes are a change");
    assert!(!change.packages_changed, "an invalid manifest keeps its packages");
    reload_importable_extensions(&service).expect_err("invalid changed manifest must fail reload");
    assert_eq!(observed.bytes, invalid);

    assert!(
        package_manifest_change(project_dir, &mut observed)
            .expect("read invalid manifest again")
            .is_none(),
        "already-observed invalid bytes must not retry reload"
    );

    let corrected = b"[project]\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = []\n";
    std::fs::write(&manifest_path, corrected).expect("write corrected manifest");
    let change = package_manifest_change(project_dir, &mut observed)
        .expect("read corrected manifest")
        .expect("corrected bytes must be observed as a change");
    assert!(
        !change.packages_changed,
        "the corrected manifest enables what the last good one did"
    );
    let extensions = reload_importable_extensions(&service).expect("corrected manifest must recover importer catalog");
    assert!(extensions.contains("txt"));
    assert_eq!(observed.bytes, corrected);
}

#[test]
fn package_manifest_change_reports_a_changed_package_set_only() {
    let project = tempfile::tempdir().expect("create project temp dir");
    let project_dir = project.path();
    let manifest_path = project_dir.join("packages.acaprj");
    let manifest = |version: &str, enabled: &str| {
        format!(
            "[project]\nversion = \"{version}\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n\
             [engine.packages]\nenabled = [{enabled}]\n"
        )
    };
    std::fs::write(&manifest_path, manifest("0.1.0", "")).expect("write initial manifest");
    let mut observed = PackageManifest::read(project_dir).expect("read initial manifest");
    let mut packages_changed = |text: &str| {
        std::fs::write(&manifest_path, text).expect("write manifest");
        package_manifest_change(project_dir, &mut observed)
            .expect("read manifest")
            .expect("manifest bytes changed")
            .packages_changed
    };

    assert!(packages_changed(&manifest("0.1.0", "\"acacia-ui\"")));
    assert!(
        !packages_changed(&manifest("0.2.0", "\"acacia-ui\"")),
        "a metadata edit leaves the packages"
    );
    assert!(
        !packages_changed("[project\nversion = \"broken\"\n"),
        "an invalid manifest keeps the packages it last resolved to"
    );
    assert!(
        !packages_changed(&manifest("0.3.0", "\"acacia-ui\"")),
        "the fixed manifest enables what the last good one did"
    );
    assert!(packages_changed(&manifest("fixed", "")));
}

#[test]
fn a_manifest_change_during_an_import_reloads_after_the_import_with_no_timer_due() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().expect("create project temp dir");
    let root = project.path().join("during-import");
    EditorSession::create_project(&root, None).expect("create project");
    let (mut session, _) = EditorSession::open_project(&root, None).expect("open project");
    let manifest_path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&root)).unwrap();
    written_ago(&manifest_path, Duration::from_secs(60));
    let mut watcher = build_import_watcher(&session).expect("watch the project");
    settle(&mut watcher, &mut session);
    assert_eq!(watcher.due(Instant::now()), None);
    assert!(session.snapshot().asset_importers.is_ok());

    std::fs::write(root.join("assets/late.txt"), b"hello").expect("write asset");
    let release = watcher.hold_test_import(&mut session, "assets/late.txt");

    let mut manifest = std::fs::read_to_string(&manifest_path).expect("read manifest");
    manifest.push_str("\n[assets.labels]\nwalking = [\"not-a-uuid\"]\n");
    std::fs::write(&manifest_path, manifest).expect("edit manifest during import");
    written_ago(&manifest_path, Duration::from_secs(30));
    watcher.note_manifest_changed();

    watcher.tick(&mut session, Instant::now());
    assert!(
        session.snapshot().asset_importers.is_ok(),
        "manifest reload waits while an import batch is in flight"
    );

    release.send(()).expect("release held import");
    let deadline = Instant::now() + Duration::from_secs(10);
    while watcher.due(Instant::now()).is_some() {
        assert!(Instant::now() < deadline, "watcher did not settle after import");
        watcher.tick(&mut session, Instant::now());
        std::thread::sleep(Duration::from_millis(2));
    }

    assert_eq!(watcher.due(Instant::now()), None);
    assert!(
        session.snapshot().asset_importers.is_err(),
        "manifest edit skipped during import must reload once the import finishes"
    );
    watcher.shutdown();
}

#[test]
fn an_unreadable_manifest_schedules_a_retry_and_settles_to_no_timer_due() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().expect("create project temp dir");
    let root = project.path().join("unreadable");
    EditorSession::create_project(&root, None).expect("create project");
    let (mut session, _) = EditorSession::open_project(&root, None).expect("open project");
    let manifest_path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&root)).unwrap();
    written_ago(&manifest_path, Duration::from_secs(60));
    let original = std::fs::read_to_string(&manifest_path).expect("read manifest");
    let mut watcher = build_import_watcher(&session).expect("watch the project");
    settle(&mut watcher, &mut session);
    let start = Instant::now();
    assert_eq!(watcher.due(start), None);

    std::fs::remove_file(&manifest_path).expect("simulate transient unreadable manifest mid-replace");
    watcher.note_manifest_changed();
    watcher.tick(&mut session, start);

    let retry = watcher
        .due(start)
        .expect("unreadable <name>.acaprj must keep a retry timer due");
    assert!(retry > start);

    std::fs::write(
        &manifest_path,
        format!("{original}\n[assets.labels]\nwalking = [\"not-a-uuid\"]\n"),
    )
    .expect("finish replacing manifest");
    written_ago(&manifest_path, Duration::from_secs(30));

    let update = watcher.tick(&mut session, retry);
    assert!(update.refresh_hints.contains(&EditorRefreshHint::Assets));
    assert!(session.snapshot().asset_importers.is_err());
    assert_eq!(watcher.due(retry), None);
    watcher.shutdown();
}

#[test]
fn editing_acaciaignore_while_open_drops_newly_ignored_and_imports_newly_allowed() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().expect("create project temp dir");
    let root = project.path().join("ignore-live");
    EditorSession::create_project(&root, None).expect("create project");
    let main_world = std::fs::read_to_string(root.join("assets/worlds/main.acacia")).expect("read main world");
    std::fs::write(root.join("assets/keep.acacia"), &main_world).expect("write keep");
    std::fs::write(root.join("assets/scratch.acacia"), &main_world).expect("write scratch");
    let (mut session, _) = EditorSession::open_project(&root, None).expect("open project");
    let keep_id = session
        .assets()
        .iter()
        .find(|asset| asset.path == "assets/keep.acacia")
        .expect("keep asset")
        .id
        .clone();
    let scratch_id = session
        .assets()
        .iter()
        .find(|asset| asset.path == "assets/scratch.acacia")
        .expect("scratch asset")
        .id
        .clone();

    let mut project_files = crate::project_files::ProjectFilesWatcher::new(&session);
    let script_refresh = ScriptRefresh::new(&session);
    let dirty = project_files.classify_for_test(&session, &script_refresh, &[root.join(".acaciaignore")]);
    assert!(dirty.ignore, "root .acaciaignore edits must set dirty.ignore");

    let mut watcher = build_import_watcher(&session).expect("watch the project");
    settle(&mut watcher, &mut session);

    for pattern in ["scratch.acacia\n", "*\n"] {
        std::fs::write(root.join(".acaciaignore"), pattern).expect("write .acaciaignore");
        watcher.note_ignore_changed();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            watcher.tick(&mut session, Instant::now());
            if watcher.due(Instant::now()).is_none() {
                break;
            }
            assert!(Instant::now() < deadline, "watcher did not settle after ignoring");
            std::thread::sleep(Duration::from_millis(2));
        }
        if pattern == "scratch.acacia\n" {
            assert!(session.assets().iter().any(|asset| asset.path == "assets/keep.acacia"));
        } else {
            assert!(session.assets().is_empty(), "wildcard must hide all project assets");
        }
        assert!(
            !session
                .assets()
                .iter()
                .any(|asset| asset.path == "assets/scratch.acacia"),
            "newly ignored asset must leave session assets"
        );

        std::fs::write(root.join(".acaciaignore"), "").expect("unignore");
        watcher.note_ignore_changed();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            watcher.tick(&mut session, Instant::now());
            if watcher.due(Instant::now()).is_none() {
                break;
            }
            assert!(Instant::now() < deadline, "watcher did not settle after unignoring");
            std::thread::sleep(Duration::from_millis(2));
        }
        let keep = session
            .assets()
            .iter()
            .find(|asset| asset.path == "assets/keep.acacia")
            .expect("keep asset present after unignoring");
        assert_eq!(keep.id, keep_id, "keep asset id must be preserved");
        let scratch = session
            .assets()
            .iter()
            .find(|asset| asset.path == "assets/scratch.acacia")
            .expect("newly allowed asset must rejoin session assets");
        assert_eq!(scratch.id, scratch_id, "newly allowed asset must keep its original id");
        assert_eq!(
            scratch.lifecycle_state,
            acacia_editor::state::AssetLifecycleState::Imported,
            "newly allowed asset must import automatically"
        );
    }
    watcher.shutdown();
}
