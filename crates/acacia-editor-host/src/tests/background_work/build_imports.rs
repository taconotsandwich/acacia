use super::*;
use crate::builds::RouteRunner;
use crate::test_support::route_runner::{failed, fixture_runner};
use crate::test_support::world_view::TestWorldView;
use acacia_editor::project::{RouteWorker, RouteWorkerError};
use serde_json::Value;
use std::sync::{Arc, Mutex, mpsc};

const CHILD: &str = "background_work::tests::build_imports::pack_imported_content_child";
const WAITING: &str = "Waiting for background imports.";

struct ContentBuilder {
    entered: mpsc::Sender<()>,
    finished: mpsc::Sender<Result<(), String>>,
    release: Mutex<mpsc::Receiver<()>>,
    target: acacia_asset::ImportTarget,
}

impl ContentBuilder {
    fn runner(self) -> Arc<dyn RouteRunner> {
        fixture_runner(move |worker, _, _, _| self.run(worker))
    }

    fn run(&self, worker: &RouteWorker) -> Result<Value, RouteWorkerError> {
        self.entered.send(()).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", CHILD, "--nocapture"])
            .env("ACACIA_BUILD_IMPORT_PROJECT", &worker.project_dir)
            .env(
                "ACACIA_BUILD_IMPORT_TARGET",
                serde_json::to_string(&self.target).unwrap(),
            )
            .output()
            .unwrap();
        let result = if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ))
        };
        self.finished.send(result.clone()).unwrap();
        if result.is_ok() {
            let _ = self.release.lock().unwrap().recv();
        }
        result.map_err(failed)?;
        Ok(Value::Null)
    }
}

#[test]
fn pack_imported_content_child() {
    let Some(root) = std::env::var_os("ACACIA_BUILD_IMPORT_PROJECT") else {
        return;
    };
    let target =
        serde_json::from_str::<acacia_asset::ImportTarget>(&std::env::var("ACACIA_BUILD_IMPORT_TARGET").unwrap())
            .unwrap();
    let root = std::path::PathBuf::from(root);
    let store = acacia_asset::ProjectImportStore::open(&root)
        .unwrap_or_else(|error| panic!("failed to load import store: {error}"));
    let asset = store.registry().lookup_by_path("assets/late.txt").unwrap();
    let bytes = store.read_output(&target, asset.id()).unwrap().unwrap();
    let group = acacia_asset::encode_asset_group(acacia_core::PackCompression::None, &[(asset.id(), bytes.as_slice())])
        .unwrap();
    std::fs::write(root.join("built.group"), group.as_bytes()).unwrap();
}

pub(super) struct Fixture {
    pub(super) temp: tempfile::TempDir,
    pub(super) session: RefCell<EditorSession>,
    pub(super) background: BackgroundWorkCoordinator,
    pub(super) render: RenderCoordinator,
    thumbnails: ThumbnailCache<image::RgbaImage>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.background.shutdown();
    }
}

impl Fixture {
    pub(super) fn new() -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir(temp.path().join("assets")).unwrap();
        std::fs::write(
            temp.path().join("build-imports.acaprj"),
            "[project]\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = [\"acacia-platform-build\", \"acacia-platform-web\"]\n",
        )
        .unwrap();
        let (session, _) = EditorSession::open_project(temp.path(), None).unwrap();
        let session = session.with_launcher(launcher_in(&temp.path().join("user")));
        let (_sender, receiver) = LogCollector::channel();
        let background = BackgroundWorkCoordinator::new(
            receiver,
            Some(Box::new(TestWorldView::new(1, 1))),
            &session,
            Rc::new(ProjectWindowCoordinator::from_installed_cli()),
        );
        let render = RenderCoordinator::new(
            Some(VisibleRenderers {
                viewport: Box::new(TestWorldView::new(1, 1)),
                asset_preview: Box::new(TestWorldView::new(1, 1)),
                game_view: Box::new(TestWorldView::new(1, 1)),
            }),
            0,
        );
        Self {
            temp,
            session: RefCell::new(session),
            background,
            render,
            thumbnails: ThumbnailCache::new(|image| image),
        }
    }

    pub(super) fn hold_import(&self) -> mpsc::Sender<()> {
        std::fs::write(self.temp.path().join("assets/late.txt"), b"imported content").unwrap();
        self.background
            .state
            .borrow_mut()
            .as_mut()
            .unwrap()
            .import_watcher
            .as_mut()
            .unwrap()
            .hold_test_import(&mut self.session.borrow_mut(), "assets/late.txt")
    }

    pub(super) fn tick(&self) -> BackgroundWorkUpdate {
        self.background.tick(
            &mut self.session.borrow_mut(),
            &self.render,
            &self.thumbnails,
            Instant::now(),
        )
    }

    pub(super) fn until(&self, ready: impl FnMut() -> bool) {
        wait_until(
            |_| {
                self.tick();
            },
            ready,
        );
    }

    fn waiting(&self) -> bool {
        self.session.borrow().jobs().iter().any(|job| job.message == WAITING)
    }
}

pub(super) fn wait_until(mut tick: impl FnMut(Instant), mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !ready() {
        assert!(Instant::now() < deadline, "background work did not settle");
        tick(Instant::now());
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn player_build_waits_for_import_and_packs_its_published_content() {
    let fixture = Fixture::new();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (finished_tx, finished_rx) = mpsc::channel();
    let (release_build_tx, release_build_rx) = mpsc::channel();
    fixture.background.set_route_runner(
        ContentBuilder {
            entered: entered_tx,
            finished: finished_tx,
            release: Mutex::new(release_build_rx),
            target: fixture
                .session
                .borrow()
                .project_import_service()
                .unwrap()
                .target()
                .clone(),
        }
        .runner(),
    );
    let release_import = fixture.hold_import();
    let start = fixture
        .background
        .start_player_build(&fixture.session, &EditorEvents::default(), false);
    assert!(start.worker_started, "{}", start.result.message);
    let mut entered_early = false;
    fixture.until(|| {
        entered_early |= entered_rx.try_recv().is_ok();
        fixture.waiting() || entered_early
    });
    let early_result = entered_early.then(|| finished_rx.recv_timeout(Duration::from_secs(30)).unwrap());
    release_import.send(()).unwrap();
    fixture.until(|| fixture.waiting() || early_result.is_some());
    if !entered_early {
        fixture.until(|| entered_rx.try_recv().is_ok());
    }
    let result = early_result.unwrap_or_else(|| finished_rx.recv_timeout(Duration::from_secs(30)).unwrap());
    std::fs::write(fixture.temp.path().join("assets/during-build.txt"), b"queued import").unwrap();
    fixture
        .background
        .state
        .borrow_mut()
        .as_mut()
        .unwrap()
        .import_watcher
        .as_mut()
        .unwrap()
        .queue_test_import("assets/during-build.txt");
    let jobs_before = fixture.session.borrow().jobs().len();
    fixture.tick();
    // Long after the queue went quiet, the import still waits for the build.
    fixture
        .background
        .state
        .borrow_mut()
        .as_mut()
        .unwrap()
        .import_watcher
        .as_mut()
        .unwrap()
        .tick(
            &mut fixture.session.borrow_mut(),
            Instant::now() + Duration::from_secs(60),
        );
    let imports_deferred = fixture.session.borrow().jobs().len() == jobs_before;
    let _ = release_build_tx.send(());
    fixture.until(|| !fixture.background.is_building());
    assert!(result.is_ok(), "build raced the editor importer: {result:?}");
    assert!(imports_deferred, "new imports must wait until the build finishes");
    let bytes = std::fs::read(fixture.temp.path().join("built.group")).unwrap();
    let group = acacia_asset::AssetGroup::from_bytes(&bytes).unwrap();
    let store = acacia_asset::ProjectImportStore::open(fixture.temp.path()).unwrap();
    let asset = store.registry().lookup_by_path("assets/late.txt").unwrap();
    assert_eq!(group.encoded_asset(asset.id()).unwrap(), b"imported content");
    assert_eq!(
        fixture
            .session
            .borrow()
            .jobs()
            .iter()
            .find(|job| Some(job.id) == start.job_id)
            .unwrap()
            .status,
        acacia_editor::session::EditorJobStatus::Succeeded,
    );
    fixture.until(|| {
        fixture
            .session
            .borrow()
            .assets()
            .iter()
            .any(|asset| asset.path == "assets/during-build.txt")
    });
    fixture.background.shutdown();
}

#[test]
fn cancelling_a_build_while_waiting_releases_the_import_handoff() {
    let fixture = Fixture::new();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (finished_tx, _finished_rx) = mpsc::channel();
    let (_release_build_tx, release_build_rx) = mpsc::channel();
    fixture.background.set_route_runner(
        ContentBuilder {
            entered: entered_tx,
            finished: finished_tx,
            release: Mutex::new(release_build_rx),
            target: fixture
                .session
                .borrow()
                .project_import_service()
                .unwrap()
                .target()
                .clone(),
        }
        .runner(),
    );
    let release_import = fixture.hold_import();
    let start = fixture
        .background
        .start_player_build(&fixture.session, &EditorEvents::default(), false);
    let job = start.job_id.unwrap();
    fixture.until(|| fixture.waiting() || !fixture.background.is_building());
    assert!(fixture.waiting(), "build must wait for the editor importer");
    fixture.background.cancel_job(&mut fixture.session.borrow_mut(), job);
    fixture.until(|| !fixture.background.is_building());
    assert!(entered_rx.try_recv().is_err(), "cancelled wait launched the CLI");
    assert_eq!(
        fixture
            .session
            .borrow()
            .jobs()
            .iter()
            .find(|entry| entry.id == job)
            .unwrap()
            .status,
        acacia_editor::session::EditorJobStatus::Cancelled,
    );
    std::fs::write(fixture.temp.path().join("assets/after-cancel.txt"), b"still imports").unwrap();
    release_import.send(()).unwrap();
    fixture.until(|| {
        fixture
            .session
            .borrow()
            .assets()
            .iter()
            .any(|asset| asset.path == "assets/after-cancel.txt")
    });
    fixture.background.shutdown();
}

#[test]
fn synchronous_player_build_drains_imports_and_keeps_their_asset_changes() {
    let (done_tx, done_rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let fixture = Fixture::new();
        let (entered_tx, _entered_rx) = mpsc::channel();
        let (finished_tx, finished_rx) = mpsc::channel();
        let (release_build_tx, release_build_rx) = mpsc::channel();
        fixture.background.set_route_runner(
            ContentBuilder {
                entered: entered_tx,
                finished: finished_tx,
                release: Mutex::new(release_build_rx),
                target: fixture
                    .session
                    .borrow()
                    .project_import_service()
                    .unwrap()
                    .target()
                    .clone(),
            }
            .runner(),
        );
        let release_import = fixture.hold_import();
        let start = fixture
            .background
            .start_player_build(&fixture.session, &EditorEvents::default(), false);
        release_build_tx.send(()).unwrap();
        release_import.send(()).unwrap();
        let report = fixture
            .background
            .wait_player_build(&fixture.session, start.job_id.unwrap())
            .unwrap();
        let result = finished_rx.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            report.report.result,
            acacia_editor_protocol::build::BuildResultKind::Succeeded
        );
        let job = fixture.session.borrow().job(start.job_id.unwrap());
        let job = job.expect("the session holds the finished job");
        assert!(job.message.starts_with("Build succeeded: "), "{job:?}");
        let update = fixture.tick();
        let store = acacia_asset::ProjectImportStore::open(fixture.temp.path()).unwrap();
        let asset = store.registry().lookup_by_path("assets/late.txt").unwrap();
        assert!(update.imported_assets.changed_ids().contains(&asset.id()));
        fixture.background.shutdown();
        let _ = done_tx.send(());
    });
    match done_rx.recv_timeout(Duration::from_secs(120)) {
        Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => {
            worker.join().expect("synchronous player build worker panicked");
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            panic!("synchronous player build did not finish within 120s");
        }
    }
}
