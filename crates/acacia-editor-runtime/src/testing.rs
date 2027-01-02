use std::path::{Path, PathBuf};

use acacia_asset::RuntimeRole;
use acacia_editor_play::{PlayError, PlayModeBackend, PlaySessionStart};
use acacia_paths::AcaciaPaths;
use acacia_test::{
    FailureKind, TestFailure, TestHost, TestLanguage, TestOptions, TestPresentation, TestSessionRequest,
    TestSessionResponse, native,
};

use super::presenter::PlayAdapter;
use super::{ControlledClock, RuntimePlayBackend};

mod adapter;
#[cfg(feature = "editor-project-tests")]
mod editor;
mod fixture;
mod managed;
mod rendering;
mod worker;

use acacia_test_host::evidence::Evidence;
pub(super) use acacia_test_host::evidence::{capture_logs, prepare_frame};

/// The offscreen World View an Editor test captures from, shared between the
/// authoring session that owns it and the backend that captures through it.
#[cfg(feature = "editor-project-tests")]
pub(super) type CaptureCell = std::cell::RefCell<Box<dyn super::editor_capture::EditorCapture>>;

/// The adapter a project test's device opens on, from the one the test asks for.
pub(super) fn play_adapter(adapter: Option<acacia_test::TestGpuAdapter>) -> PlayAdapter {
    match adapter {
        None => PlayAdapter::Project,
        Some(acacia_test::TestGpuAdapter::Hardware) => PlayAdapter::Hardware,
        Some(acacia_test::TestGpuAdapter::Software) => PlayAdapter::Software,
    }
}

/// What the host asks of one case beyond its descriptor.
struct CaseStart {
    artifact_root: PathBuf,
    user_root: PathBuf,
    update_baselines: bool,
    import_worker: Option<PathBuf>,
}

pub(super) struct TestSession {
    case: acacia_test_host::TestSession,
    #[cfg(feature = "editor-project-tests")]
    _editor_host: Option<editor::EditorTestHost>,
}

impl RuntimePlayBackend {
    /// The fixture nodes of the running project test, by the names the case
    /// gives them, for a test that drives the case's game through the host.
    #[cfg(any(test, feature = "test-support"))]
    pub fn test_fixture_aliases(
        &self,
    ) -> Option<&std::collections::BTreeMap<String, acacia_script_host::reference::NodeId>> {
        self.test_session.as_ref().map(|session| session.case.aliases())
    }

    pub(super) fn dispatch_test(&mut self, request: TestSessionRequest) -> Result<TestSessionResponse, PlayError> {
        match request {
            TestSessionRequest::Discover {
                project_root,
                gpu_adapter,
            } => {
                if self.is_active() || self.test_session.is_some() {
                    return Err(PlayError::AlreadyActive);
                }
                let mut tests = native::discover().map_err(|error| PlayError::backend(error.to_string()))?;
                if managed::has_scripts(&project_root) {
                    self.test_host = Some(TestHost::App);
                    self.test_gpu_adapter = gpu_adapter;
                    let operation = (|| {
                        self.enter(PlaySessionStart::new(&fixture::empty(), &project_root))?;
                        tests.extend(managed::discover(self)?);
                        Ok(())
                    })();
                    let cleanup = self.exit();
                    self.test_host = None;
                    self.test_gpu_adapter = None;
                    operation.and(cleanup)?;
                }
                tests.sort_by(|left, right| left.id.cmp(&right.id));
                for pair in tests.windows(2) {
                    if pair[0].id == pair[1].id {
                        return Err(PlayError::backend(format!(
                            "duplicate project test identity {}",
                            pair[0].id
                        )));
                    }
                }
                Ok(TestSessionResponse::Discovered { tests })
            }
            TestSessionRequest::Start {
                project_root,
                id,
                options,
                artifact_root,
                user_root,
                update_baselines,
                import_worker,
            } => {
                if self.is_active() || self.test_session.is_some() {
                    return Err(PlayError::AlreadyActive);
                }
                if let Err(failure) = preflight(&project_root, &options, self.linked_packages) {
                    return Ok(TestSessionResponse::Rejected { failure });
                }
                let case = CaseStart {
                    artifact_root,
                    user_root,
                    update_baselines,
                    import_worker,
                };
                match self.start_test(&project_root, &id, *options, case) {
                    Ok(response) => Ok(response),
                    Err(failure) => {
                        let failure = match acacia_test::ProjectTestWorker::shutdown_test_worker(self) {
                            Ok(()) => failure,
                            Err(mut cleanup) => {
                                cleanup.message =
                                    format!("{}; test startup cleanup failed: {}", failure.message, cleanup.message);
                                let actual = acacia_test::engine::failure_actual(&cleanup).cloned();
                                acacia_test::engine::set_failure_actual(
                                    &mut cleanup,
                                    Some(serde_json::json!({ "startup": failure, "cleanup": actual })),
                                );
                                cleanup
                            }
                        };
                        Ok(TestSessionResponse::Rejected { failure })
                    }
                }
            }
            TestSessionRequest::Advance => self.advance_test(Vec::new(), 0),
            TestSessionRequest::AdvanceInstances { events, paused_ms } => self.advance_test(events, paused_ms),
            TestSessionRequest::Finish { cancel } => self.finish_test(cancel),
        }
    }

    fn start_test(
        &mut self,
        root: &Path,
        id: &str,
        options: TestOptions,
        case: CaseStart,
    ) -> Result<TestSessionResponse, TestFailure> {
        let CaseStart {
            artifact_root,
            user_root,
            update_baselines,
            import_worker,
        } = case;
        #[cfg(feature = "editor-project-tests")]
        let mut editor_host = if options.host == TestHost::Editor {
            Some(editor::EditorTestHost::open(
                root,
                &options.fixture,
                import_worker.as_deref(),
            )?)
        } else {
            None
        };
        #[cfg(feature = "editor-project-tests")]
        if options.presentation == TestPresentation::Offscreen
            && let Some(host) = &mut editor_host
        {
            let open = super::editor_capture::opener(&resolve_packages(root)?)?;
            let (width, height) = self.viewport_size();
            self.test_editor_viewport =
                Some(host.install_viewport(open, width, height, acacia_test::engine::test_gpu_adapter(&options))?);
        }
        #[cfg(not(feature = "editor-project-tests"))]
        {
            let _ = import_worker;
            if options.host == TestHost::Editor {
                return Err(editor_host_unavailable());
            }
        }
        #[cfg(feature = "editor-project-tests")]
        let mut world = if editor_host.is_some() {
            fixture::empty()
        } else {
            fixture::load(root, &options.fixture).map_err(setup)?
        };
        #[cfg(not(feature = "editor-project-tests"))]
        let mut world = fixture::load(root, &options.fixture).map_err(setup)?;
        let aliases = fixture::aliases(&world);
        let native_descriptor = native::discover()?.into_iter().find(|test| test.id == id);
        if native_descriptor.is_some() {
            native::begin(id, aliases.clone(), options.clone())?;
            #[cfg(feature = "editor-project-tests")]
            if let Some(host) = &editor_host {
                native::install_editor_host(host.native_callback())?;
            }
            fixture::append_driver(&mut world).map_err(setup)?;
        }
        self.user_paths = Some(AcaciaPaths::from_root(&user_root));
        self.set_controlled_clock(ControlledClock {
            frame_delta: options.frame_delta,
            fixed_delta: options.fixed_delta,
        })
        .map_err(setup)?;
        let mut evidence = Evidence::new(artifact_root, root, id, update_baselines).map_err(setup)?;
        let offscreen = options.host == TestHost::App && options.presentation == TestPresentation::Offscreen;
        self.test_offscreen = offscreen;
        self.test_host = Some(options.host);
        self.test_gpu_adapter = acacia_test::engine::test_gpu_adapter(&options);
        let (width, height) = self.viewport_size();
        self.enter_with(PlaySessionStart::new(&world, root), |app| {
            evidence.install(app);
            if offscreen {
                rendering::install(app, root, width, height)?;
            }
            native::install_gameplay_fault_observer(&mut app.world)
                .map_err(|error| PlayError::backend(error.to_string()))?;
            Ok(())
        })
        .map_err(setup)?;
        let play = self.session.as_mut().expect("enter installed the play session");
        capture_logs(&mut play.app.world);
        if options.requires.iter().any(|requirement| requirement == "csharp")
            && !acacia_runtime::managed_test_host_loaded(&play.app.world)
        {
            return Err(TestFailure::new(
                FailureKind::Capability,
                "required test capability is unavailable: csharp",
            ));
        }
        evidence.collect();
        let mut descriptor = match native_descriptor {
            Some(descriptor) => descriptor,
            None => managed::discover(self)
                .map_err(setup)?
                .into_iter()
                .find(|test| test.id == id)
                .ok_or_else(|| setup(format!("unknown project test: {id}")))?,
        };
        descriptor.options = options;
        #[cfg(feature = "editor-project-tests")]
        let callback = editor_host.as_ref().map(editor::EditorTestHost::managed_callback);
        #[cfg(not(feature = "editor-project-tests"))]
        let callback = None;
        let managed = descriptor.language == TestLanguage::Csharp;
        let mut session = TestSession {
            case: acacia_test_host::TestSession::new(descriptor, evidence, aliases),
            #[cfg(feature = "editor-project-tests")]
            _editor_host: editor_host,
        };
        let start = if managed {
            pollster::block_on(session.case.start_managed(self, callback))
        } else {
            Ok(())
        };
        // A rejected initial command can leave managed hooks awaiting a frame.
        // Keep the case and authoring scope alive for the shared cleanup path.
        self.test_session = Some(session);
        start?;
        let state = self.test_session.as_mut().unwrap().case.progress();
        Ok(TestSessionResponse::Progress { state })
    }

    /// Advance the running case by one frame, after it took what `events`
    /// tell of the games beside it. Its time limit does not count `paused_ms`.
    fn advance_test(
        &mut self,
        events: Vec<acacia_test::TestInstanceEvent>,
        paused_ms: u64,
    ) -> Result<TestSessionResponse, PlayError> {
        let mut session = self.test_session.take().ok_or(PlayError::NotActive)?;
        let paused = std::time::Duration::from_millis(paused_ms);
        let state = pollster::block_on(session.case.advance_instances(self, events, paused));
        self.test_session = Some(session);
        Ok(TestSessionResponse::Progress { state })
    }

    fn finish_test(&mut self, cancel: bool) -> Result<TestSessionResponse, PlayError> {
        let session = self.test_session.take().ok_or(PlayError::NotActive)?;
        let result = pollster::block_on(session.case.finish(self, cancel));
        self.test_offscreen = false;
        self.test_host = None;
        self.test_gpu_adapter = None;
        #[cfg(feature = "editor-project-tests")]
        {
            self.test_editor_viewport = None;
        }
        Ok(TestSessionResponse::Finished {
            result: Box::new(result),
        })
    }
}

fn setup(error: impl std::fmt::Display) -> TestFailure {
    TestFailure::new(FailureKind::Setup, error.to_string())
}

#[cfg(not(feature = "editor-project-tests"))]
fn editor_host_unavailable() -> TestFailure {
    TestFailure::new(
        FailureKind::Capability,
        "Editor project tests require a worker built with the editor-project-tests feature",
    )
}

/// The engine packages the project at `root` resolves.
fn resolve_packages(root: &Path) -> Result<acacia_engine_packages::ResolvedEnginePackages, TestFailure> {
    acacia_project::manifest::ProjectManifest::load(root)
        .map_err(setup)?
        .resolve_engine_packages()
        .map_err(setup)
}

fn preflight(root: &Path, options: &TestOptions, linked_packages: &[&str]) -> Result<(), TestFailure> {
    acacia_test::engine::validate_test_options(options)
        .map_err(|error| TestFailure::new(FailureKind::Setup, error.to_string()))?;
    if !matches!(options.host, TestHost::App | TestHost::Editor) || options.presentation == TestPresentation::Windowed {
        return Err(TestFailure::new(
            FailureKind::Capability,
            "this worker supports App and Editor Headless/Offscreen presentation",
        ));
    }
    if options.host == TestHost::Editor {
        #[cfg(feature = "editor-project-tests")]
        editor::validate_fixture(root, &options.fixture)?;
        #[cfg(not(feature = "editor-project-tests"))]
        return Err(editor_host_unavailable());
    }
    let packages = resolve_packages(root)?;
    let rendering = packages.contains("acacia-rendering");
    if (options.presentation == TestPresentation::Offscreen
        || acacia_test::engine::test_gpu_adapter(&options).is_some())
        && !rendering
    {
        return Err(TestFailure::new(
            FailureKind::Capability,
            "GPU-backed tests require the rendering package in the project and worker",
        ));
    }
    #[cfg(feature = "editor-project-tests")]
    if options.host == TestHost::Editor && options.presentation == TestPresentation::Offscreen {
        super::editor_capture::opener(&packages)?;
    }
    // A package's capability needs the project to enable it and this worker
    // to link it, as Play itself does.
    let linked = |package: &str| {
        packages.contains(package)
            && super::project_config::first_unlinked_package(linked_packages, [package]).is_none()
    };
    for requirement in &options.requires {
        let supported = match requirement.as_str() {
            "app" | "clock.frame" | "clock.fixed" | "logs" | "snapshots" => true,
            "rust" => RuntimePlayBackend::project_has_native_scripts(root, RuntimeRole::Client),
            "csharp" => true,
            "headless" => options.presentation == TestPresentation::Headless,
            "offscreen" | "render.capture" | "snapshots.image" => {
                rendering && options.presentation == TestPresentation::Offscreen
            }
            "editor" | "editor.authoring" => options.host == TestHost::Editor,
            "input" => options.host != TestHost::Editor && packages.contains("acacia-input"),
            "ui" => options.host != TestHost::Editor && packages.contains("acacia-ui"),
            "physics2d" => linked("acacia-physics2d"),
            "physics3d" => linked("acacia-physics3d"),
            _ => false,
        };
        if !supported {
            return Err(TestFailure::new(
                FailureKind::Capability,
                format!("required test capability is unavailable: {requirement}"),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/testing.rs"]
mod tests;
