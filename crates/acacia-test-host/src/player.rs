use std::{
    collections::BTreeMap,
    fmt, io,
    path::{Path, PathBuf},
};

use acacia_runtime::{EnvOverrides, TestAppMode, TestAppOptions};
use acacia_script_rs::NodeRef;
use acacia_test::{
    FailureKind, ProjectTestWorker, TestFailure, TestHost, TestLanguage, TestOptions, TestPresentation,
    TestSessionRequest, TestSessionResponse, native,
};

use crate::{Host, TestSession, evidence::Evidence, worker::WorkerServeError};

mod boot;
mod tcp;
use crate::runtime_host::ApplicationHost;
pub use tcp::run_packaged_player_tcp;

#[derive(Debug)]
pub enum PackagedPlayerError {
    Stdio(WorkerServeError),
    Bind { port: u16, source: io::Error },
    ConfigureTransport(io::Error),
    AcceptTimeout { timeout_secs: u64 },
    Accept(io::Error),
    RemoteSetup(TestFailure),
    Serve(io::Error),
}

impl fmt::Display for PackagedPlayerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stdio(source) => fmt::Display::fmt(source, f),
            Self::Bind { source, .. } => write!(f, "bind Player test transport: {source}"),
            Self::ConfigureTransport(source) => fmt::Display::fmt(source, f),
            Self::AcceptTimeout { timeout_secs } => {
                write!(f, "Player test transport did not connect within {timeout_secs} seconds")
            }
            Self::Accept(source) => write!(f, "accept Player test transport: {source}"),
            Self::RemoteSetup(source) => fmt::Display::fmt(source, f),
            Self::Serve(source) => write!(f, "serve Player test transport: {source}"),
        }
    }
}

impl std::error::Error for PackagedPlayerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Stdio(source) => Some(source),
            Self::Bind { source, .. }
            | Self::ConfigureTransport(source)
            | Self::Accept(source)
            | Self::Serve(source) => Some(source),
            Self::RemoteSetup(source) => Some(source),
            Self::AcceptTimeout { .. } => None,
        }
    }
}

/// Serve Player test sessions over stdio, discovering the packed project data
/// with the user `overrides` the entry point read.
pub fn run_packaged_player(overrides: EnvOverrides) -> Result<(), PackagedPlayerError> {
    crate::worker::serve_stdio(&mut PlayerWorker {
        overrides,
        ..PlayerWorker::default()
    })
    .map_err(PackagedPlayerError::Stdio)
}

#[derive(Default)]
struct PlayerWorker {
    host: ApplicationHost,
    session: Option<TestSession>,
    remote: Option<crate::evidence::RemoteEvidence>,
    user: Option<tempfile::TempDir>,
    /// The packed project data the platform resolved, or `None` to discover it.
    data_dir: Option<PathBuf>,
    /// The user overrides discovery applies when `data_dir` is `None`.
    overrides: EnvOverrides,
}

impl ProjectTestWorker for PlayerWorker {
    fn evidence(
        &mut self,
        request: acacia_test::EvidenceRequest,
    ) -> Result<acacia_test::EvidenceResponse, TestFailure> {
        if self.session.is_some() {
            return Err(setup("evidence transfer requires an idle case"));
        }
        self.remote
            .as_mut()
            .ok_or_else(|| capability("this Player uses local evidence files"))?
            .request(request)
    }

    fn test_session(&mut self, request: TestSessionRequest) -> Result<TestSessionResponse, TestFailure> {
        match request {
            TestSessionRequest::Discover { gpu_adapter, .. } => {
                self.ensure_idle()?;
                let user = tempfile::tempdir().map_err(setup)?;
                let mut tests = native::discover()?;
                let mut app = acacia_runtime::build_test_app(
                    self.data_dir.clone(),
                    self.overrides.clone(),
                    TestAppOptions {
                        mode: TestAppMode::Discover,
                        software_adapter: gpu_adapter.map(software_adapter),
                        user_root: user.path().to_owned(),
                    },
                    |app, _| {
                        #[cfg(feature = "managed")]
                        tests.extend(boot::managed_tests(&mut app.world)?);
                        #[cfg(not(feature = "managed"))]
                        let _ = app;
                        Ok(())
                    },
                )
                .map_err(|error| boot::failure(error, None))?;
                app.shutdown()
                    .map_err(|error| TestFailure::new(FailureKind::Teardown, error.to_string()))?;
                tests.sort_by(|left, right| left.id.cmp(&right.id));
                for pair in tests.windows(2) {
                    if pair[0].id == pair[1].id {
                        return Err(setup(format!("duplicate test identity {}", pair[0].id)));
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
                ..
            } => {
                self.ensure_idle()?;
                let outcome = self.start(&project_root, &id, *options, artifact_root, user_root, update_baselines);
                match outcome {
                    Ok(response) => Ok(response),
                    Err(failure) => {
                        let cleanup = self.shutdown_test_worker();
                        if let Err(mut cleanup) = cleanup {
                            cleanup.message = format!("{failure}; cleanup: {}", cleanup.message);
                            return Err(cleanup);
                        }
                        Ok(TestSessionResponse::Rejected { failure })
                    }
                }
            }
            TestSessionRequest::Advance => {
                let session = self.session.as_mut().ok_or_else(|| setup("no active Player test"))?;
                Ok(TestSessionResponse::Progress {
                    state: pollster::block_on(session.advance(&mut self.host)),
                })
            }
            TestSessionRequest::Finish { cancel } => {
                let session = self.session.take().ok_or_else(|| setup("no active Player test"))?;
                Ok(TestSessionResponse::Finished {
                    result: Box::new(pollster::block_on(session.finish(&mut self.host, cancel))),
                })
            }
        }
    }

    fn shutdown_test_worker(&mut self) -> Result<(), TestFailure> {
        let result = pollster::block_on(crate::shutdown(&mut self.host, self.session.take()));
        self.user = None;
        result
    }
}

impl PlayerWorker {
    fn remote(data_dir: Option<PathBuf>, overrides: EnvOverrides) -> Result<Self, TestFailure> {
        Ok(Self {
            remote: Some(crate::evidence::RemoteEvidence::new()?),
            data_dir,
            overrides,
            ..Default::default()
        })
    }

    fn ensure_idle(&self) -> Result<(), TestFailure> {
        if self.session.is_some() || self.host.is_active() {
            Err(setup("Player test host is already active"))
        } else {
            Ok(())
        }
    }

    fn start(
        &mut self,
        project: &Path,
        id: &str,
        options: TestOptions,
        artifacts: PathBuf,
        user_root: PathBuf,
        update: bool,
    ) -> Result<TestSessionResponse, TestFailure> {
        options.validate().map_err(setup)?;
        if options.host != TestHost::Player || options.presentation == TestPresentation::Windowed {
            return Err(capability(
                "packaged worker requires Player with Headless or Offscreen presentation",
            ));
        }
        let mut descriptor = native::discover()?.into_iter().find(|test| test.id == id);
        let mut aliases = BTreeMap::<String, NodeRef>::new();
        let (evidence, user_root) = if let Some(remote) = &self.remote {
            let user = tempfile::tempdir().map_err(setup)?;
            let user_root = user.path().to_owned();
            self.user = Some(user);
            (remote.evidence(id, update).map_err(setup)?, user_root)
        } else {
            (Evidence::new(artifacts, project, id, update).map_err(setup)?, user_root)
        };
        let clock = acacia_app::ControlledClock {
            frame_delta_secs: options.frame_delta_secs,
            fixed_delta_secs: options.fixed_delta_secs,
        };
        let mut rejected = None;
        let app = acacia_runtime::build_test_app(
            self.data_dir.clone(),
            self.overrides.clone(),
            TestAppOptions {
                mode: TestAppMode::Run,
                software_adapter: options.gpu_adapter.map(software_adapter),
                user_root,
            },
            |app, info| {
                evidence.install(app);
                #[cfg(feature = "managed")]
                let managed = boot::managed_tests(&mut app.world)?;
                if let Err(failure) = boot::preflight(info, &options, boot::managed_host_loaded(&app.world)) {
                    let message = failure.to_string();
                    rejected = Some(failure);
                    return Err(message);
                }
                #[cfg(feature = "managed")]
                if descriptor.is_none() {
                    descriptor = managed.into_iter().find(|test| test.id == id);
                }
                let descriptor = descriptor
                    .as_mut()
                    .ok_or_else(|| format!("unknown Player test: {id}"))?;
                descriptor.options = options.clone();
                aliases = boot::aliases(&app.world);
                acacia_runtime::apply_controlled_clock(app, clock).map_err(|error| error.to_string())?;
                if descriptor.language == TestLanguage::Rust {
                    native::begin(id, aliases.clone(), options.clone()).map_err(|error| error.to_string())?;
                    boot::append_driver(&mut app.world);
                }
                native::install_gameplay_fault_observer(&mut app.world).map_err(|error| error.to_string())?;
                Ok(())
            },
        )
        .map_err(|error| boot::failure(error, rejected))?;
        self.host = ApplicationHost::new(app, clock, options.presentation)?;
        let descriptor = descriptor.ok_or_else(|| setup("Player boot did not prepare the test"))?;
        let managed = descriptor.language == TestLanguage::Csharp;
        let session = TestSession::new(descriptor, evidence, aliases);
        self.session = Some(session);
        let session = self.session.as_mut().expect("test session was just installed");
        if managed {
            pollster::block_on(session.start_managed(&mut self.host, None))?;
        }
        let state = session.progress();
        Ok(TestSessionResponse::Progress { state })
    }
}

fn software_adapter(adapter: acacia_test::TestGpuAdapter) -> acacia_core::SoftwareAdapterPolicy {
    match adapter {
        acacia_test::TestGpuAdapter::Hardware => acacia_core::SoftwareAdapterPolicy::Forbid,
        acacia_test::TestGpuAdapter::Software => acacia_core::SoftwareAdapterPolicy::Require,
    }
}

fn setup(error: impl std::fmt::Display) -> TestFailure {
    TestFailure::new(FailureKind::Setup, error.to_string())
}
fn capability(error: impl Into<String>) -> TestFailure {
    TestFailure::new(FailureKind::Capability, error)
}

#[cfg(test)]
#[path = "tests/player/mod.rs"]
mod tests;
