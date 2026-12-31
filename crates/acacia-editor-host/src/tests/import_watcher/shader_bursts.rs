//! A burst of saves to different shader sources imports as one batch, and
//! every batch compiles the project's changed shaders once, so the burst
//! compiles them once, from the bytes the burst left. A settled batch still
//! waits for the watcher's one slot, and the rescan fixture waits out both the
//! window and the import its scan queued.
//!
//! The sources are compute roots, which the editor host's own build of
//! acacia-import compiles for a project with acacia-compute; surface materials
//! need its `acacia-rendering3d`, which only the composition roots turn on.
//! Each save names its entry point after itself, so the entry point a shader's
//! package holds shows which save compiled.

use std::path::PathBuf;
use std::time::Duration;

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_shader::ShaderLibrary;

use super::pending::BATCH_QUIET;
use super::*;

const FIRST_PATH: &str = "assets/first.wgsl";
const SECOND_PATH: &str = "assets/second.wgsl";

/// A compute root whose one entry point is `entry`.
fn wgsl(entry: &str) -> String {
    format!("@compute @workgroup_size(1) fn {entry}() {{}}\n")
}

/// An open project with both roots imported, `first_0` and `second_0`, and
/// its watcher. The watcher hears only the saves a test queues, at the times
/// it ticks.
struct Project {
    root: PathBuf,
    session: EditorSession,
    watcher: ImportWatcher,
    first: AssetId,
    second: AssetId,
    _temp: tempfile::TempDir,
}

impl Project {
    fn open() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("bursts");
        drop(EditorSession::create_project(&root, None).unwrap());
        let manifest_path = acacia_project::manifest::find_project_manifest(&root).unwrap();
        let mut manifest: toml::Table = toml::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
        let enabled = manifest["engine"]["packages"]["enabled"].as_array_mut().unwrap();
        for package in ["acacia-rendering", "acacia-compute"] {
            let package = toml::Value::from(package);
            if !enabled.contains(&package) {
                enabled.push(package);
            }
        }
        std::fs::write(&manifest_path, toml::to_string(&manifest).unwrap()).unwrap();
        std::fs::write(root.join(FIRST_PATH), wgsl("first_0")).unwrap();
        std::fs::write(root.join(SECOND_PATH), wgsl("second_0")).unwrap();

        let (session, _) = EditorSession::open_project(&root, None).unwrap();
        session.project_import_service().unwrap().import_all().unwrap();
        let mut watcher = build_import_watcher(&session).unwrap();
        let unwatched = temp.path().join("unwatched");
        std::fs::create_dir(&unwatched).unwrap();
        watcher.watcher = AssetWatcher::new(unwatched).unwrap();
        let store = ProjectImportStore::open(&root).unwrap();
        let id = |path| store.registry().lookup_by_path(path).unwrap().id();
        let (first, second) = (id(FIRST_PATH), id(SECOND_PATH));
        let project = Self {
            root,
            session,
            watcher,
            first,
            second,
            _temp: temp,
        };
        assert_eq!(project.compiled(first), ["first_0"]);
        assert_eq!(project.compiled(second), ["second_0"]);
        project
    }

    /// Save `contents` to `path`, as the watch reports once it settles.
    fn save(&mut self, path: &str, contents: &str) {
        std::fs::write(self.root.join(path), contents).unwrap();
        self.watcher.queue_test_import(path);
    }

    fn tick(&mut self, now: Instant) {
        self.watcher.tick(&mut self.session, now);
    }

    /// Tick at `now` until the import in flight finishes.
    fn finish(&mut self, now: Instant) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while self.watcher.in_flight.is_some() {
            assert!(Instant::now() < deadline, "the import never finished");
            self.tick(now);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The status of each import the watcher ran. Each one committed a
    /// generation and compiled the shaders it changed.
    fn imports(&self) -> Vec<EditorJobStatus> {
        self.session
            .jobs()
            .into_iter()
            .filter(|job| job.kind == EditorJobKind::ImportAssets)
            .map(|job| job.status)
            .collect()
    }

    /// The entry points of the package the last import published for
    /// `shader`.
    fn compiled(&self, shader: AssetId) -> Vec<String> {
        let bytes = ProjectImportStore::open(&self.root)
            .unwrap()
            .read_shader_library(&ImportTarget::editor())
            .unwrap()
            .expect("the import published a shader library");
        let shader = format!("project://{shader}");
        ShaderLibrary::decode(&bytes)
            .unwrap()
            .iter()
            .filter(|(key, _)| key.shader == shader)
            .flat_map(|(_, package)| package.entries().iter().map(|entry| entry.name.clone()))
            .collect()
    }

    fn close(mut self) {
        self.watcher.shutdown();
    }
}

#[test]
fn a_burst_of_saves_to_two_shaders_compiles_them_once_with_the_last_bytes() {
    let mut project = Project::open();
    let mut now = Instant::now();
    // Each save settles within the window of the one before it.
    for entry in ["first_1", "first_2", "first_3"] {
        project.save(FIRST_PATH, &wgsl(entry));
        project.tick(now);
        now += BATCH_QUIET / 2;
    }
    project.save(SECOND_PATH, &wgsl("second_1"));
    project.tick(now);
    project.tick(now + BATCH_QUIET - Duration::from_millis(1));
    assert!(project.imports().is_empty(), "the burst is still settling");

    project.tick(now + BATCH_QUIET);
    project.finish(now + BATCH_QUIET);
    assert_eq!(project.imports(), [EditorJobStatus::Succeeded]);
    assert_eq!(
        project.compiled(project.first),
        ["first_3"],
        "the import compiled the last save"
    );
    assert_eq!(
        project.compiled(project.second),
        ["second_1"],
        "the import compiled the other shader's save"
    );

    project.tick(now + BATCH_QUIET * 8);
    assert_eq!(project.imports().len(), 1, "nothing was left to import");
    project.close();
}

#[test]
fn saves_spaced_past_the_window_compile_once_each() {
    let mut project = Project::open();
    let mut now = Instant::now();
    for (round, entry) in ["first_1", "first_2", "first_3"].into_iter().enumerate() {
        project.save(FIRST_PATH, &wgsl(entry));
        project.tick(now);
        assert_eq!(project.imports().len(), round);
        now += BATCH_QUIET;
        project.tick(now);
        project.finish(now);
        assert_eq!(project.imports(), vec![EditorJobStatus::Succeeded; round + 1]);
        assert_eq!(project.compiled(project.first), [entry]);
        now += BATCH_QUIET;
    }
    project.close();
}

/// A save that settles on the tick a requested import takes the one slot
/// waits for that import, and imports once the slot is free again.
#[test]
fn a_settled_save_waits_while_a_requested_import_holds_the_slot() {
    let mut project = Project::open();
    let start = Instant::now();
    project.save(FIRST_PATH, &wgsl("first_1"));
    project.tick(start);
    std::fs::write(project.root.join(SECOND_PATH), wgsl("second_1")).unwrap();
    project
        .watcher
        .request_import(&mut project.session, vec![SECOND_PATH.to_owned()], false);
    project.tick(start + BATCH_QUIET);
    let flight = project.watcher.in_flight.as_ref().expect("the requested import runs");
    assert_eq!(flight.requested.as_deref(), Some([SECOND_PATH.to_owned()].as_slice()));
    assert!(
        project.watcher.pending_imports.has_pending(),
        "the save waits for the slot"
    );

    project.finish(start + BATCH_QUIET);
    assert_eq!(project.imports(), vec![EditorJobStatus::Succeeded; 2]);
    assert_eq!(project.compiled(project.second), ["second_1"]);
    assert_eq!(project.compiled(project.first), ["first_1"]);
    project.close();
}

/// A root that arrives without a watch event is found by the rescan, and the
/// rescan fixture returns only once its import has run.
#[test]
fn the_rescan_fixture_returns_once_the_root_it_found_is_imported() {
    let mut project = Project::open();
    let path = "assets/third.wgsl";
    std::fs::write(project.root.join(path), wgsl("third_0")).unwrap();
    fixture::rescan(&mut project.watcher, &mut project.session);
    assert!(project.watcher.in_flight.is_none(), "the rescan's import finished");
    assert!(
        !project.watcher.pending_imports.has_pending(),
        "nothing the rescan queued is left"
    );
    let third = ProjectImportStore::open(&project.root)
        .unwrap()
        .registry()
        .lookup_by_path(path)
        .unwrap()
        .id();
    assert_eq!(project.compiled(third), ["third_0"]);
    project.close();
}

/// A save that lands while an import is in flight waits for it, then imports
/// on its own.
#[test]
fn a_save_during_an_import_ends_in_an_import_of_its_bytes() {
    let mut project = Project::open();
    let start = Instant::now();
    project.save(FIRST_PATH, &wgsl("first_1"));
    project.tick(start);
    project.tick(start + BATCH_QUIET);
    assert!(project.watcher.in_flight.is_some());

    project.save(SECOND_PATH, &wgsl("second_1"));
    let saved = start + BATCH_QUIET * 2;
    project.tick(saved);
    project.finish(saved);
    assert_eq!(project.imports(), [EditorJobStatus::Succeeded]);
    assert_eq!(project.compiled(project.first), ["first_1"]);
    assert_eq!(project.compiled(project.second), ["second_0"]);
    assert!(project.watcher.pending_imports.has_pending(), "the save waits");

    project.tick(saved + BATCH_QUIET);
    project.finish(saved + BATCH_QUIET);
    assert_eq!(project.imports(), vec![EditorJobStatus::Succeeded; 2]);
    assert_eq!(project.compiled(project.second), ["second_1"]);
    project.close();
}
