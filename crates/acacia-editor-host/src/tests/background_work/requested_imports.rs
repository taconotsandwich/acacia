use super::build_imports::Fixture;
use acacia_asset::{ImportTarget, ProjectImportStore, Sha256Digest};
use acacia_core::AssetId;
use acacia_editor::session::{EditorJobId, EditorJobSnapshot, EditorJobStatus};
use acacia_import::FailedLoad;

impl Fixture {
    fn request_import(&self, source: &str) -> EditorJobId {
        std::fs::write(self.temp.path().join(source), source).unwrap();
        self.background
            .request_asset_import(&mut self.session.borrow_mut(), source.into(), false)
            .unwrap()
    }

    fn job(&self, id: EditorJobId) -> EditorJobSnapshot {
        self.session.borrow().job(id).unwrap()
    }

    fn finished(&self, id: EditorJobId) -> EditorJobSnapshot {
        self.until(|| !matches!(self.job(id).status, EditorJobStatus::Queued | EditorJobStatus::Running));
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
    let session = fixture.session.borrow();
    let assets = session.assets();
    let asset = assets.iter().find(|asset| asset.path == "assets/hero.txt").unwrap();
    assert_eq!(job.result.unwrap()["assetId"], asset.id);
    drop(session);
    fixture.background.shutdown();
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
