use super::build_imports::Fixture;
use acacia_editor::session::{EditorJobId, EditorJobSnapshot, EditorJobStatus};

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
        self.until(|| {
            !matches!(
                self.job(id).status,
                EditorJobStatus::Queued | EditorJobStatus::Running
            )
        });
        self.job(id)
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
    let asset = assets
        .iter()
        .find(|asset| asset.path == "assets/hero.txt")
        .unwrap();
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
