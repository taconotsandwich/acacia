mod case;
pub use case::run_image_case;
mod execution;

use crate::{TestBuildRequest, TestImage, worker::WorkerClient};
use acacia_test::{FailureKind, TestDescriptor, TestFailure, TestSessionRequest, TestSessionResponse};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub struct TestRunner {
    active: Mutex<BTreeMap<String, Arc<AtomicBool>>>,
    build: Arc<ProjectImageBuilder>,
    build_timeout: Duration,
}

type ProjectImageBuilder =
    dyn Fn(&Path, TestBuildRequest, &Arc<AtomicBool>) -> Result<TestImage, TestFailure> + Send + Sync;

impl TestRunner {
    /// A runner that builds project images with `overrides`, the user
    /// overrides the entry point read.
    #[cfg(feature = "build")]
    pub fn new(overrides: crate::EnvOverrides) -> Self {
        Self::with_builder(move |project, request, canceled| {
            crate::project_image(project, request, &overrides, canceled)
        })
    }

    pub fn with_builder(
        build: impl Fn(&Path, TestBuildRequest, &Arc<AtomicBool>) -> Result<TestImage, TestFailure> + Send + Sync + 'static,
    ) -> Self {
        Self {
            active: Mutex::new(BTreeMap::new()),
            build: Arc::new(build),
            build_timeout: crate::DEFAULT_BUILD_TIMEOUT,
        }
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
        let image = (self.build)(
            &project,
            TestBuildRequest {
                timeout: self.build_timeout,
                ..Default::default()
            },
            &canceled,
        )?;
        discover_image(&image, &project, canceled, None)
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
    let timeout = Duration::from_secs(60);
    let mut backend = WorkerClient::spawn(
        image,
        None,
        false,
        timeout,
        Arc::clone(&canceled),
        Instant::now() + timeout,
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
                    .map_err(|error| TestFailure::new(FailureKind::Setup, error))?;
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
