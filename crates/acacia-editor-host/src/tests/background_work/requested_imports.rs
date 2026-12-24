use super::build_imports::Fixture;
use crate::test_support::world_view::TestWorldView;
use crate::world_view::extensions::WorldViewImportStore;
use acacia_asset::{FailedLoad, ImportTarget, ProjectImportStore, Sha256Digest};
use acacia_core::AssetId;
use acacia_editor::play::{PlayError, PlayFailedLoad, PlayModeBackend, PlaySessionStart, PlayStepResult, PlayViewport};
use acacia_editor::session::{EditorJobId, EditorJobSnapshot, EditorJobStatus};
use acacia_editor::state::ConsoleLevel;
use acacia_loader::{ArtifactReader, AssetError, AssetEvent};
use acacia_node::NodeFile;
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

impl Fixture {
    fn request_import(&self, source: &str) -> EditorJobId {
        self.request_imports(&[source], false)
    }

    /// Write each source, then ask for all of them in one import.
    fn request_imports(&self, sources: &[&str], force: bool) -> EditorJobId {
        for source in sources {
            std::fs::write(self.temp.path().join(source), source).unwrap();
        }
        let sources = sources.iter().map(|source| (*source).into()).collect();
        self.background
            .request_asset_import(&mut self.session.borrow_mut(), sources, force)
            .unwrap()
    }

    fn asset_at(&self, path: &str) -> String {
        let session = self.session.borrow();
        let assets = session.assets();
        assets.iter().find(|asset| asset.path == path).unwrap().id.clone()
    }

    fn job(&self, id: EditorJobId) -> EditorJobSnapshot {
        self.session.borrow().job(id).unwrap()
    }

    fn finished(&self, id: EditorJobId) -> EditorJobSnapshot {
        self.until(|| !running(&self.job(id)));
        self.job(id)
    }

    fn request_failed_load_retry(&self, asset_id: AssetId, object_sha256: Sha256Digest) -> Option<EditorJobId> {
        self.background.request_failed_load_retry(
            &mut self.session.borrow_mut(),
            FailedLoad {
                asset_id,
                object_sha256,
                message: "the output does not decode".into(),
            },
        )
    }

    /// Publish `bytes` as the editor's output of `source` under the same
    /// import, as an engine that wrote another shape would have left it, and
    /// answer the asset and the digest of the bytes.
    fn make_output_stale(&self, source: &str, bytes: &[u8]) -> (AssetId, Sha256Digest) {
        let root = self.temp.path();
        let target = ImportTarget::editor();
        let store = ProjectImportStore::open(root).unwrap();
        let id = store.registry().lookup_by_path(source).unwrap().id();
        let mut record = store
            .manifest(&target)
            .and_then(|manifest| manifest.record_for_output(id))
            .unwrap()
            .clone();
        drop(store);
        let mut write = ProjectImportStore::begin_write(root).unwrap();
        let savepoint = write.begin_savepoint().unwrap();
        let staged = savepoint.output_dir().join("stale.bin");
        std::fs::write(&staged, bytes).unwrap();
        let prepared = savepoint.prepare(&[staged]).unwrap();
        let stale = prepared.outputs().next().unwrap().object_sha256().clone();
        record.outputs[0].object_sha256 = stale.clone();
        write.manifest_mut(&target).upsert(record).unwrap();
        write.publish_savepoint(prepared).unwrap();
        write.commit().unwrap();
        (id, stale)
    }

    /// Wait for every job to end, any auto-import the requested sources'
    /// writes started among them, so no worker writes the store after.
    fn settled(&self) {
        self.until(|| self.session.borrow().jobs().iter().all(|job| !running(job)));
    }

    fn undo_label(&self) -> String {
        self.session.borrow().snapshot().undo_label
    }

    fn published_digest(&self, id: AssetId) -> Sha256Digest {
        ProjectImportStore::open(self.temp.path())
            .unwrap()
            .manifest(&ImportTarget::editor())
            .and_then(|manifest| manifest.output(id))
            .unwrap()
            .object_sha256
            .clone()
    }
}

fn running(job: &EditorJobSnapshot) -> bool {
    matches!(job.status, EditorJobStatus::Queued | EditorJobStatus::Running)
}

#[test]
fn a_requested_import_runs_on_the_worker_and_reports_through_its_job() {
    let fixture = Fixture::new();
    let job = fixture.request_import("assets/hero.txt");
    assert_eq!(
        fixture.job(job).status,
        EditorJobStatus::Queued,
        "asking for an import does no importing"
    );

    let job = fixture.finished(job);
    assert_eq!(job.status, EditorJobStatus::Succeeded, "{}", job.message);
    assert_eq!(job.message, "Imported hero.txt.");
    assert_eq!(job.label, "Import hero.txt");
    assert_eq!(
        job.result.unwrap(),
        serde_json::json!({ "assetIds": [fixture.asset_at("assets/hero.txt")] })
    );
    fixture.background.shutdown();
}

#[test]
fn several_requested_assets_import_in_one_job_that_names_them_in_the_order_asked() {
    let fixture = Fixture::new();
    let job = fixture.finished(fixture.request_imports(&["assets/second.txt", "assets/first.txt"], false));

    assert_eq!(job.status, EditorJobStatus::Succeeded, "{}", job.message);
    assert_eq!(job.label, "Import 2 assets");
    assert_eq!(job.message, "Imported 2 assets.");
    assert_eq!(
        job.result.unwrap(),
        serde_json::json!({
            "assetIds": [fixture.asset_at("assets/second.txt"), fixture.asset_at("assets/first.txt")]
        })
    );
    fixture.background.shutdown();
}

#[test]
fn only_a_forced_request_runs_the_importer_over_a_current_import() {
    let fixture = Fixture::new();
    let imported = fixture.finished(fixture.request_import("assets/hero.txt"));
    assert_eq!(imported.status, EditorJobStatus::Succeeded, "{}", imported.message);
    let (id, stale) = fixture.make_output_stale("assets/hero.txt", b"written by an older engine");

    let current = fixture.finished(fixture.request_import("assets/hero.txt"));
    assert_eq!(current.status, EditorJobStatus::Succeeded, "{}", current.message);
    assert_eq!(fixture.published_digest(id), stale, "a current import is reused");

    let forced = fixture.finished(fixture.request_imports(&["assets/hero.txt"], true));
    assert_eq!(forced.status, EditorJobStatus::Succeeded, "{}", forced.message);
    assert_ne!(fixture.published_digest(id), stale, "the source was imported again");
    fixture.background.shutdown();
}

#[test]
fn a_requested_import_is_one_undo_step_that_takes_back_the_sources_it_added() {
    let fixture = Fixture::new();
    let job = fixture.finished(fixture.request_imports(&["assets/hero.txt", "assets/guest.txt"], false));
    assert_eq!(job.status, EditorJobStatus::Succeeded, "{}", job.message);
    fixture.settled();
    assert_eq!(fixture.undo_label(), "Import 2 assets");

    let hero = fixture.temp.path().join("assets/hero.txt");
    let guest = fixture.temp.path().join("assets/guest.txt");
    let undone = fixture.session.borrow_mut().undo();
    assert!(undone.is_success(), "{undone:?}");
    assert!(!hero.exists() && !guest.exists(), "one undo takes back both sources");
    assert!(!fixture.session.borrow().snapshot().can_undo, "the import was one step");
    let redone = fixture.session.borrow_mut().redo();
    assert!(redone.is_success(), "{redone:?}");
    assert!(hero.exists() && guest.exists());
    fixture.background.shutdown();
}

/// Another program published while the asset history replays from the
/// generation before it: an import that began on the other publish has no
/// step that could replay, so it applies and records none.
#[test]
fn an_import_built_on_a_publish_the_history_does_not_know_records_no_step() {
    let fixture = Fixture::new();
    let first = fixture.finished(fixture.request_import("assets/hero.txt"));
    assert_eq!(first.status, EditorJobStatus::Succeeded, "{}", first.message);
    fixture.settled();
    fixture.make_output_stale("assets/hero.txt", b"written by another program");

    let later = fixture.finished(fixture.request_import("assets/guest.txt"));
    assert_eq!(later.status, EditorJobStatus::Succeeded, "{}", later.message);
    fixture.asset_at("assets/guest.txt");
    assert_ne!(
        fixture.undo_label(),
        "Import assets/guest.txt",
        "the later import left no step"
    );
    let warned = fixture
        .session
        .borrow()
        .snapshot()
        .console_entries
        .into_iter()
        .any(|entry| entry.level == ConsoleLevel::Warn && entry.message.contains("The import left no undo step"));
    assert!(warned, "the console says the import left no undo step");
    fixture.background.shutdown();
}

/// Start, two imports and Stop through the editor's routes: Stop answers
/// at once with one job on the worker, which leaves one undo step.
#[test]
fn an_asset_editing_batch_imports_in_one_background_job_that_is_one_undo_step() {
    use acacia_editor_protocol::routes::api;
    use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};

    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir(temp.path().join("assets")).unwrap();
    std::fs::write(
        temp.path().join("acacia.toml"),
        "[project]\nname = \"asset-editing\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let (session, _) = acacia_editor::session::EditorSession::open_project(temp.path(), None).unwrap();
    let services = crate::editor_services::fixture::services_for_session(session);
    let metrics = crate::render_coordinator::tick::EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    };
    let dispatch = |request: EditorHostRequest| {
        let response = services.dispatch(&acacia_editor::host::EditorHost, metrics, &request);
        assert!(response.is_success(), "{}: {response:?}", request.api);
        response.message
    };
    let import = |path: &str| {
        std::fs::write(temp.path().join(path), path).unwrap();
        EditorHostRequest::new(api::PROJECT_IMPORT).with_argument("paths", EditorHostValue::List(vec![path.into()]))
    };
    let thumbnails = crate::thumbnails::ThumbnailCache::new(|image: image::RgbaImage| image);
    let until = |ready: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !ready() {
            assert!(Instant::now() < deadline, "background work did not settle");
            let mut session = services.session().borrow_mut();
            services
                .background()
                .tick(&mut session, services.render(), &thumbnails, Instant::now());
            drop(session);
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let jobs = || services.session().borrow().jobs();

    dispatch(EditorHostRequest::new(api::EDITOR_SESSION_ASSETS_START_ASSET_EDITING));
    dispatch(import("assets/hero.txt"));
    dispatch(import("assets/guest.txt"));
    assert!(jobs().is_empty(), "imports wait for the stop");
    let stopped = dispatch(EditorHostRequest::new(api::EDITOR_SESSION_ASSETS_STOP_ASSET_EDITING));
    assert_eq!(stopped, "Importing 2 assets.");
    let [job] = jobs()
        .try_into()
        .unwrap_or_else(|jobs| panic!("one job imports the batch: {jobs:?}"));
    assert!(running(&job), "the stop answers while the import runs: {job:?}");
    assert!(!services.session().borrow().snapshot().can_undo);

    until(&|| !running(&services.session().borrow().job(job.id).unwrap()));
    let job = services.session().borrow().job(job.id).unwrap();
    assert_eq!(job.status, EditorJobStatus::Succeeded, "{}", job.message);
    until(&|| jobs().iter().all(|job| !running(job)));
    assert_eq!(services.session().borrow().snapshot().undo_label, "Import 2 assets");
    let undone = services.session().borrow_mut().undo();
    assert!(undone.is_success(), "{undone:?}");
    for path in ["assets/hero.txt", "assets/guest.txt"] {
        assert!(!temp.path().join(path).exists(), "one undo takes back {path}");
    }
    assert!(!services.session().borrow().snapshot().can_undo);
    services.shutdown();
}

#[test]
fn requested_imports_wait_for_the_slot_and_cancel_while_they_wait() {
    let fixture = Fixture::new();
    let release = fixture.hold_import();
    let cancelled = fixture.request_import("assets/cancelled.txt");
    let waiting = fixture.request_import("assets/waiting.txt");
    fixture.tick();
    assert_eq!(fixture.job(cancelled).status, EditorJobStatus::Queued);
    assert_eq!(fixture.job(waiting).status, EditorJobStatus::Queued);

    fixture
        .background
        .cancel_job(&mut fixture.session.borrow_mut(), cancelled);
    assert_eq!(
        fixture.job(cancelled).status,
        EditorJobStatus::Cancelled,
        "no worker has to answer for an import that never started"
    );

    release.send(()).unwrap();
    let job = fixture.finished(waiting);
    assert_eq!(job.status, EditorJobStatus::Succeeded, "{}", job.message);
    assert_eq!(fixture.job(cancelled).status, EditorJobStatus::Cancelled);
    fixture.background.shutdown();
}

#[test]
fn a_failed_load_is_imported_again_from_source_once_per_object() {
    let fixture = Fixture::new();
    let imported = fixture.finished(fixture.request_import("assets/hero.txt"));
    assert_eq!(imported.status, EditorJobStatus::Succeeded, "{}", imported.message);
    let (id, stale) = fixture.make_output_stale("assets/hero.txt", b"written by an older engine");

    let job = fixture.request_failed_load_retry(id, stale.clone()).unwrap();
    let job = fixture.finished(job);
    assert_eq!(job.status, EditorJobStatus::Succeeded, "{}", job.message);
    let fresh = fixture.published_digest(id);
    assert_ne!(fresh, stale, "the source was imported again");
    assert_eq!(
        fixture.request_failed_load_retry(id, stale),
        None,
        "a consumer that fails to load an object again asks once"
    );

    let job = fixture.request_failed_load_retry(id, fresh.clone()).unwrap();
    let job = fixture.finished(job);
    assert_eq!(job.status, EditorJobStatus::Failed, "{}", job.message);
    assert!(
        job.message.contains("imported again from source, which failed too"),
        "{}",
        job.message
    );
    assert_eq!(
        fixture.published_digest(id),
        fresh,
        "a fresh object is not imported again"
    );
    fixture.background.shutdown();
}

/// A running game that failed to decode the loads it hands over.
#[derive(Debug, Default)]
struct FailingGame {
    active: bool,
    world: Option<NodeFile>,
    failed: Vec<PlayFailedLoad>,
}

impl PlayModeBackend for FailingGame {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let PlaySessionStart { world, .. } = start;
        self.active = true;
        self.world = Some(world.clone());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        Ok(PlayStepResult {
            frame: u64::from(frames),
            failed_loads: std::mem::take(&mut self.failed),
            ..PlayStepResult::default()
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.active = false;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.world.clone().ok_or(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

#[test]
fn a_load_a_running_game_failed_to_decode_is_imported_again_from_source() {
    let fixture = Fixture::new();
    let imported = fixture.finished(fixture.request_import("assets/hero.txt"));
    assert_eq!(imported.status, EditorJobStatus::Succeeded, "{}", imported.message);
    let (id, stale) = fixture.make_output_stale("assets/hero.txt", b"written by an older engine");
    {
        let mut session = fixture.session.borrow_mut();
        session.new_world(Some("assets/worlds/play.acacia".to_string()));
        session
            .install_play_backend(FailingGame {
                failed: vec![PlayFailedLoad {
                    asset_id: id,
                    object_sha256: stale.to_string(),
                    message: "deserialization error: bad header".to_owned(),
                }],
                ..FailingGame::default()
            })
            .unwrap();
        session.enter_play_mode().unwrap();
        session.step_play_mode(1).unwrap();
    }

    fixture.tick();

    let label = format!("Import asset {id} again from source");
    let retry = fixture
        .session
        .borrow()
        .jobs()
        .into_iter()
        .find(|job| job.label == label)
        .expect("the game's failed load asks for an import from source");
    let retry = fixture.finished(retry.id);
    assert_eq!(retry.status, EditorJobStatus::Succeeded, "{}", retry.message);
    assert_ne!(fixture.published_digest(id), stale, "the source was imported again");
    fixture.background.shutdown();
}

#[test]
fn a_load_the_editor_reports_again_and_again_is_imported_again_once() {
    let fixture = Fixture::new();
    let imported = fixture.finished(fixture.request_import("assets/hero.txt"));
    assert_eq!(imported.status, EditorJobStatus::Succeeded, "{}", imported.message);
    let (id, stale) = fixture.make_output_stale("assets/hero.txt", b"written by an older engine");
    let report = || {
        fixture.session.borrow().editor_state().report_failed_load(FailedLoad {
            asset_id: id,
            object_sha256: stale.clone(),
            message: "deserialization error: bad header".to_owned(),
        });
    };
    let label = format!("Import asset {id} again from source");
    let retries = || {
        fixture
            .session
            .borrow()
            .jobs()
            .into_iter()
            .filter(|job| job.label == label)
            .map(|job| job.id)
            .collect::<Vec<_>>()
    };

    report();
    report();
    fixture.tick();
    let asked = retries();
    assert_eq!(asked.len(), 1, "two reports in one frame ask once");
    let retry = fixture.finished(asked[0]);
    assert_eq!(retry.status, EditorJobStatus::Succeeded, "{}", retry.message);
    assert_ne!(fixture.published_digest(id), stale, "the source was imported again");

    report();
    fixture.tick();
    assert_eq!(retries(), asked, "a later report of the same object asks no more");
    assert!(fixture.session.borrow_mut().take_failed_loads().is_empty());
    fixture.background.shutdown();
}

#[test]
fn an_output_a_world_view_failed_to_decode_is_imported_again_from_source() {
    let fixture = Fixture::new();
    let imported = fixture.finished(fixture.request_import("assets/hero.txt"));
    assert_eq!(imported.status, EditorJobStatus::Succeeded, "{}", imported.message);
    let (id, stale) = fixture.make_output_stale("assets/hero.txt", b"written by an older engine");
    let root = fixture.temp.path();
    let imports = WorldViewImportStore::new(
        root.to_path_buf(),
        Arc::new(ProjectImportStore::open(root).unwrap()),
        ImportTarget::editor(),
    );
    let mut view = TestWorldView::new(1, 1);
    view.import_store = Some(imports.clone());
    fixture.render.test_views_mut().viewport = Box::new(view);
    let unreadable = RefCell::new(None);
    let removed = HashSet::new();
    let artifacts = imports.artifacts(&unreadable, &removed);

    assert_eq!(artifacts.read(id).as_deref(), Some(&b"written by an older engine"[..]));
    artifacts.undecodable(id, "deserialization error: bad header".to_owned());
    imports.report_decode_failures(&[AssetEvent::Failed {
        id,
        error: Arc::new(AssetError::Deserialize("bad header".to_owned())),
    }]);
    fixture.tick();

    let label = format!("Import asset {id} again from source");
    let retries: Vec<_> = fixture
        .session
        .borrow()
        .jobs()
        .into_iter()
        .filter(|job| job.label == label)
        .collect();
    assert_eq!(
        retries.len(),
        1,
        "the view's failed loads ask once for an import from source"
    );
    let retry = fixture.finished(retries[0].id);
    assert_eq!(retry.status, EditorJobStatus::Succeeded, "{}", retry.message);
    assert_ne!(fixture.published_digest(id), stale, "the source was imported again");
    assert!(unreadable.take().is_none(), "every output read");
    fixture.background.shutdown();
}
