use std::path::{Path, PathBuf};

use acacia_import::{HostPluginRole, ProjectImportService};

impl super::ImportWatcher {
    pub(crate) fn queue_test_import(&mut self, path: &str) {
        self.pending_imports.note(path.to_owned());
    }

    /// Run the rescan a newly arrived folder asks for, then the imports it
    /// queues, as ticks between two session calls would. Only the graph schema
    /// tests, which need the graph package, use it.
    #[cfg(feature = "editor-package-acacia-graph")]
    pub(crate) fn run_test_rescan(&mut self, session: &mut acacia_editor::session::EditorSession) {
        self.reconciliation.request();
        self.tick(session);
        assert!(!self.reconciliation.is_pending(), "the rescan ran");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while self.in_flight.is_some() || self.dependency_index_retry_in_flight {
            assert!(
                std::time::Instant::now() < deadline,
                "the rescan's imports never finished"
            );
            std::thread::yield_now();
            self.tick(session);
        }
    }

    pub(crate) fn hold_test_import(
        &mut self,
        session: &mut acacia_editor::session::EditorSession,
        path: &str,
    ) -> std::sync::mpsc::Sender<()> {
        use super::{events::ImportWorkerMessage, flight::ImportFlight};
        use acacia_import::{ImportBatchCancellation, ImportBatchCompletion};

        let job_id = session.enqueue_job(
            acacia_editor::session::EditorJobKind::ImportAssets,
            "Controlled background import",
        );
        session.start_job(job_id);
        self.in_flight = Some(ImportFlight::new(
            job_id,
            ImportBatchCancellation::new(),
            vec![path.to_owned()],
        ));
        let service = self.import_service.clone();
        let path = self.project_dir.join(path);
        let tx = self.tx.clone();
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        self.worker_threads.push(std::thread::spawn(move || {
            let mut transaction = service.begin().unwrap();
            let outcome = transaction.import_file(&path).unwrap();
            entered_tx.send(()).unwrap();
            let _ = release_rx.recv();
            let generation_sha256 = transaction.commit().unwrap();
            let dependency_index = service
                .dependency_index_for_generation(&generation_sha256)
                .map_err(|error| error.to_string());
            tx.send(ImportWorkerMessage::Completed {
                job_id,
                completion: ImportBatchCompletion::Published {
                    outcomes: vec![outcome],
                    generation_sha256,
                },
                dependency_index: Some(dependency_index),
            })
            .unwrap();
        }));
        entered_rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("import holds the writer lease");
        release_tx
    }
}

pub(super) fn fixture_project_import_service(project_dir: &Path) -> ProjectImportService {
    let executable = PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the fixture worker"),
    );
    ProjectImportService::open_with_worker(
        project_dir,
        HostPluginRole::Client,
        &acacia_asset::ImportTarget::default(),
        &executable,
    )
    .expect("open fixture-backed project import service")
}
