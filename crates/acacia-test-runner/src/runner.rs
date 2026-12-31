mod case;
mod games;
mod instances;
mod phase;
pub use case::run_image_case;
mod execution;

use crate::{
    TestBuildRequest, TestImage, TestSuite,
    plan::{OpenPlans, UnavailablePlans},
    worker::{STARTUP_TIMEOUT, WorkerClient},
};
use acacia_test::{FailureKind, TestDescriptor, TestFailure, TestSessionRequest, TestSessionResponse};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub struct TestRunner {
    active: Mutex<BTreeMap<String, Arc<AtomicBool>>>,
    build: Arc<ProjectImageBuilder>,
    open_plans: OpenPlans,
    build_timeout: Duration,
    nextest_override: Option<PathBuf>,
}

type ProjectImageBuilder =
    dyn Fn(&Path, TestBuildRequest, &RunImages, &Arc<AtomicBool>) -> Result<TestImage, TestFailure> + Send + Sync;

/// Where the images of one run or discovery are bundled. With `build`, that is
/// the run's `RunFolder`, which no other run of the project shares, so a run
/// in the same project folder that builds its own Player image does not
/// replace the one this run starts. Nothing takes the folder until a build
/// asks for a bundle in it, and it goes when the run ends.
pub(crate) struct RunImages {
    #[cfg(feature = "build")]
    pub(crate) folder: acacia_run::RunFolder,
}

impl RunImages {
    fn new(project: &Path) -> Self {
        #[cfg(not(feature = "build"))]
        let _ = project;
        Self {
            #[cfg(feature = "build")]
            folder: acacia_run::RunFolder::new(project),
        }
    }
}

impl TestRunner {
    /// A runner that builds project images, and the other games of a test's
    /// Play plan, with `overrides`, the user overrides the entry point read.
    /// Each run bundles its Player image into a folder of its own.
    #[cfg(feature = "build")]
    pub fn new(overrides: crate::EnvOverrides) -> Self {
        let game_overrides = overrides.clone();
        Self::with_run_builder(move |project, request, images, canceled| {
            crate::project_image(project, request, &overrides, Some(&images.folder), canceled)
        })
        .with_play_plans(Arc::new(move |project, build_timeout| {
            Box::new(crate::plan::project::ProjectPlans::new(
                project,
                build_timeout,
                game_overrides.clone(),
            ))
        }))
    }

    pub fn with_builder(
        build: impl Fn(&Path, TestBuildRequest, &Arc<AtomicBool>) -> Result<TestImage, TestFailure> + Send + Sync + 'static,
    ) -> Self {
        Self::with_run_builder(move |project, request, _, canceled| build(project, request, canceled))
    }

    /// A runner whose `build` makes each image of a run, bundling it into the
    /// images of that run.
    pub(crate) fn with_run_builder<B>(build: B) -> Self
    where
        B: Fn(&Path, TestBuildRequest, &RunImages, &Arc<AtomicBool>) -> Result<TestImage, TestFailure>
            + Send
            + Sync
            + 'static,
    {
        Self {
            active: Mutex::new(BTreeMap::new()),
            build: Arc::new(build),
            open_plans: Arc::new(|_, _| Box::new(UnavailablePlans)),
            build_timeout: crate::DEFAULT_BUILD_TIMEOUT,
            nextest_override: None,
        }
    }

    /// Run the other games of a test's Play plan from the plans `open` gives.
    #[cfg(any(test, feature = "build"))]
    pub(crate) fn with_play_plans(mut self, open: OpenPlans) -> Self {
        self.open_plans = open;
        self
    }

    /// Override the pinned `cargo-nextest` executable path used for Cargo script tests.
    pub fn with_nextest_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.nextest_override = Some(path.into());
        self
    }

    pub fn with_build_timeout(mut self, timeout: Duration) -> Result<Self, TestFailure> {
        TestBuildRequest {
            timeout,
            ..Default::default()
        }
        .deadline()?;
        self.build_timeout = timeout;
        Ok(self)
    }

    pub fn discover(&self, project: &Path, canceled: Arc<AtomicBool>) -> Result<Vec<TestDescriptor>, TestFailure> {
        self.discover_suite(project, TestSuite::All, canceled)
    }

    pub fn discover_suite(
        &self,
        project: &Path,
        suite: TestSuite,
        canceled: Arc<AtomicBool>,
    ) -> Result<Vec<TestDescriptor>, TestFailure> {
        let _span = tracing::info_span!(
            target: "acacia::test_runner",
            "test_discover",
            project = %project.display(),
        )
        .entered();
        check_discovery_cancellation(&canceled)?;
        let project = project.canonicalize().map_err(infrastructure)?;
        let discovery_id = uuid::Uuid::new_v4().to_string();
        self.active
            .lock()
            .map_err(infrastructure)?
            .insert(discovery_id.clone(), Arc::clone(&canceled));
        let _registration = Registration {
            active: &self.active,
            run_id: &discovery_id,
        };
        check_discovery_cancellation(&canceled)?;
        let mut tests = Vec::new();
        if suite.includes_engine() {
            let images = RunImages::new(&project);
            let image = (self.build)(
                &project,
                TestBuildRequest {
                    timeout: self.build_timeout,
                    ..Default::default()
                },
                &images,
                &canceled,
            )?;
            tests.extend(discover_image(&image, &project, Arc::clone(&canceled), None)?);
        }
        if suite.includes_cargo() {
            let cargo_cases = self.discover_cargo_cases(&project, suite, &canceled)?;
            tests.extend(cargo_cases.into_iter().map(|case| case.descriptor));
        }
        ensure_unique_identities(&tests)?;
        Ok(tests)
    }

    pub(super) fn discover_cargo_cases(
        &self,
        project: &Path,
        suite: TestSuite,
        canceled: &Arc<AtomicBool>,
    ) -> Result<Vec<crate::nextest::CargoTestCase>, TestFailure> {
        #[cfg(feature = "build")]
        {
            let _ = suite;
            let deadline = TestBuildRequest {
                timeout: self.build_timeout,
                ..Default::default()
            }
            .deadline()?;
            crate::nextest::exec::discover_cargo_tests(project, self.nextest_override.as_deref(), deadline, canceled)
        }
        #[cfg(not(feature = "build"))]
        {
            let _ = (project, canceled);
            if suite == TestSuite::Cargo {
                Err(TestFailure::new(
                    FailureKind::Capability,
                    "Cargo script tests require acacia-test-runner built with the `build` feature",
                ))
            } else {
                Ok(Vec::new())
            }
        }
    }

    pub fn cancel_all(&self) {
        if let Ok(active) = self.active.lock() {
            for canceled in active.values() {
                canceled.store(true, Ordering::Release);
            }
        }
    }
}

struct Registration<'a> {
    active: &'a Mutex<BTreeMap<String, Arc<AtomicBool>>>,
    run_id: &'a str,
}
impl Drop for Registration<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.active.lock() {
            active.remove(self.run_id);
        }
    }
}

fn discover_image(
    image: &TestImage,
    project: &Path,
    canceled: Arc<AtomicBool>,
    gpu_adapter: Option<acacia_test::TestGpuAdapter>,
) -> Result<Vec<TestDescriptor>, TestFailure> {
    check_discovery_cancellation(&canceled)?;
    let mut backend = WorkerClient::spawn(
        image,
        None,
        false,
        STARTUP_TIMEOUT,
        Arc::clone(&canceled),
        Instant::now() + STARTUP_TIMEOUT,
        &BTreeMap::new(),
    )
    .map_err(infrastructure)?;
    let response = backend.test_session(TestSessionRequest::Discover {
        project_root: project.to_owned(),
        gpu_adapter,
    });
    if canceled.load(Ordering::Acquire) {
        backend
            .abort()
            .map_err(|error| TestFailure::new(FailureKind::Teardown, error))?;
        if let Err(failure) = response
            && failure.kind != FailureKind::Infrastructure
        {
            return Err(failure);
        }
        return Err(discovery_canceled());
    }
    backend.begin_cleanup();
    let shutdown = backend.shutdown();
    let response = match (response, shutdown) {
        (Ok(response), Ok(())) => response,
        (Err(failure), Ok(())) => return Err(failure),
        (Ok(_), Err(error)) => return Err(infrastructure(error)),
        (Err(mut failure), Err(shutdown)) => {
            failure.kind = FailureKind::Infrastructure;
            failure.message = format!("{}; worker shutdown: {shutdown}", failure.message);
            return Err(failure);
        }
    };
    match response {
        TestSessionResponse::Discovered { tests } => {
            let mut identities = BTreeSet::new();
            for test in &tests {
                test.validate()
                    .map_err(|error| TestFailure::new(FailureKind::Setup, error.to_string()))?;
                if !identities.insert(&test.id) {
                    return Err(TestFailure::new(
                        FailureKind::Setup,
                        format!("duplicate test identity: {}", test.id),
                    ));
                }
            }
            Ok(tests)
        }
        TestSessionResponse::Rejected { failure } => Err(failure),
        _ => Err(infrastructure("test worker did not return discovery results")),
    }
}

fn ensure_unique_identities(tests: &[TestDescriptor]) -> Result<(), TestFailure> {
    let mut identities = BTreeSet::new();
    for test in tests {
        test.validate()
            .map_err(|error| TestFailure::new(FailureKind::Setup, error.to_string()))?;
        if !identities.insert(&test.id) {
            return Err(TestFailure::new(
                FailureKind::Setup,
                format!("duplicate test identity: {}", test.id),
            ));
        }
    }
    Ok(())
}

fn check_discovery_cancellation(canceled: &AtomicBool) -> Result<(), TestFailure> {
    if canceled.load(Ordering::Acquire) {
        Err(discovery_canceled())
    } else {
        Ok(())
    }
}

fn discovery_canceled() -> TestFailure {
    TestFailure::new(FailureKind::Canceled, "project test discovery canceled")
}

fn infrastructure(error: impl std::fmt::Display) -> TestFailure {
    TestFailure::new(FailureKind::Infrastructure, error.to_string())
}
