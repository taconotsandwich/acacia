use std::{collections::BTreeMap, path::Path, time::Duration};
use web_time::Instant;

use acacia_script_host::reference::NodeId;
#[cfg(feature = "native")]
use acacia_test::native;
use acacia_test::{FailureKind, TestDescriptor, TestFailure, TestLanguage, TestProgress, TestResult, TestStatus};

use crate::{Host, evidence::Evidence, managed};

pub struct TestSession {
    descriptor: TestDescriptor,
    /// When the first frame began, so loading doesn't count against the case's time limit.
    started: Option<Instant>,
    frames: u64,
    fixed_ticks: u64,
    status: TestStatus,
    failures: Vec<TestFailure>,
    evidence: Evidence,
    aliases: BTreeMap<String, NodeId>,
}

impl TestSession {
    pub fn new(descriptor: TestDescriptor, evidence: Evidence, aliases: BTreeMap<String, NodeId>) -> Self {
        Self {
            descriptor,
            started: None,
            frames: 0,
            fixed_ticks: 0,
            status: TestStatus::Running,
            failures: Vec::new(),
            evidence,
            aliases,
        }
    }

    pub async fn start_managed(
        &mut self,
        host: &mut dyn Host,
        editor_callback: Option<usize>,
    ) -> Result<(), TestFailure> {
        let progress = managed::start(
            host,
            &self.descriptor.id,
            &self.aliases,
            &self.evidence.root,
            editor_callback,
        )
        .map_err(|error| TestFailure::new(FailureKind::Setup, error.to_string()))?;
        self.accept(host, progress).await
    }

    pub fn artifact_root(&self) -> &Path {
        &self.evidence.root
    }
    pub fn aliases(&self) -> &BTreeMap<String, NodeId> {
        &self.aliases
    }

    pub fn progress(&mut self) -> TestProgress {
        TestProgress {
            status: self.status,
            frames: self.frames,
            fixed_ticks: self.fixed_ticks,
            failures: self.failures.clone(),
            commands: Vec::new(),
            logs: self.evidence.drain_logs(),
        }
    }

    pub async fn advance(&mut self, host: &mut dyn Host) -> TestProgress {
        if self.status == TestStatus::Running {
            let elapsed = self.started.get_or_insert_with(Instant::now).elapsed();
            let (max_frames, timeout_ms) = (self.descriptor.options.max_frames, self.descriptor.options.timeout_ms);
            if self.frames >= max_frames {
                self.fail(TestFailure::new(
                    FailureKind::Timeout,
                    format!("test exceeded its budget of {max_frames} frames"),
                ));
            } else if elapsed >= Duration::from_millis(timeout_ms) {
                self.fail(TestFailure::new(
                    FailureKind::Timeout,
                    format!("test exceeded its time budget of {timeout_ms} ms"),
                ));
            } else {
                let outcome = host.step();
                self.collect(host);
                match outcome {
                    Ok(()) => {
                        let result = match self.poll(host) {
                            Ok(progress) => self.accept(host, progress).await,
                            Err(error) => Err(TestFailure::new(FailureKind::Script, error)),
                        };
                        if let Err(failure) = result {
                            self.fail(failure);
                        }
                    }
                    Err(error) => self.fail(TestFailure::new(FailureKind::Script, error.to_string())),
                }
                #[cfg(feature = "native")]
                for failure in native::drain_gameplay_faults() {
                    self.fail(failure);
                }
            }
        }
        self.progress()
    }

    fn collect(&mut self, host: &mut dyn Host) {
        let (frames, fixed_ticks) = host.clock();
        self.frames = self.frames.max(frames);
        self.fixed_ticks = self.fixed_ticks.max(fixed_ticks);
        host.capture_logs();
        self.evidence.collect();
        let (frame, fixed_tick) = self.evidence.clock();
        self.frames = self.frames.max(frame);
        self.fixed_ticks = self.fixed_ticks.max(fixed_tick);
    }

    pub async fn finish(mut self, host: &mut dyn Host, cancel: bool) -> TestResult {
        if cancel || self.status == TestStatus::Running || !self.failures.is_empty() {
            if cancel {
                self.fail(TestFailure::new(FailureKind::Canceled, "test run canceled"));
            }
            match self.descriptor.language {
                #[cfg(feature = "native")]
                TestLanguage::Rust => native::cancel(),
                TestLanguage::Csharp if host.is_active() => {
                    match managed::cancel(host, self.frames, self.fixed_ticks) {
                        Ok(progress) => self.finish_managed(host, progress).await,
                        Err(error) => self.fail(TestFailure::new(FailureKind::Teardown, error.to_string())),
                    }
                }
                _ => {}
            }
        }
        // Capture before shutdown as well as through its world-owned sink: a
        // failed managed cleanup may intentionally retain the live world.
        self.collect(host);
        if let Err(error) = host.shutdown() {
            self.fail(TestFailure::new(FailureKind::Teardown, error.to_string()));
        }
        host.capture_logs();
        self.evidence.collect();
        #[cfg(feature = "native")]
        for failure in native::drain_gameplay_faults() {
            self.fail(failure);
        }
        #[cfg(feature = "native")]
        native::clear_gameplay_fault_observer();
        #[cfg(feature = "native")]
        if self.descriptor.language == TestLanguage::Rust {
            if let Some(snapshot) = native::snapshot() {
                for failure in snapshot.failures {
                    self.fail(failure);
                }
                if snapshot.status == TestStatus::Running {
                    self.fail(TestFailure::new(
                        FailureKind::Teardown,
                        "native test remained active after shutdown",
                    ));
                }
            }
            for command in native::drain_commands() {
                if let Err(error) = self.evidence.accept(command, self.frames, self.fixed_ticks) {
                    self.fail(TestFailure::new(FailureKind::Teardown, error.to_string()));
                }
            }
            if let Err(error) = native::clear() {
                self.fail(error);
            }
        }
        for failure in self.evidence.validate() {
            self.fail(failure);
        }
        let status = if self.failures.is_empty() && self.status == TestStatus::Passed {
            TestStatus::Passed
        } else if !self.failures.is_empty()
            && self
                .failures
                .iter()
                .all(|failure| failure.kind == FailureKind::Canceled)
        {
            TestStatus::Canceled
        } else {
            if self.failures.is_empty() {
                self.fail(TestFailure::new(
                    FailureKind::Infrastructure,
                    "test ended without completing",
                ));
            }
            TestStatus::Failed
        };
        TestResult {
            logs: self.evidence.logs(),
            descriptor: self.descriptor,
            status,
            frames: self.frames,
            fixed_ticks: self.fixed_ticks,
            elapsed_ms: self
                .started
                .map_or(0, |started| started.elapsed().as_millis().min(u64::MAX as u128) as u64),
            failures: self.failures,
            observations: self.evidence.observations,
            measurements: Vec::new(),
            artifacts: self.evidence.artifacts,
        }
    }

    async fn finish_managed(&mut self, host: &mut dyn Host, mut progress: TestProgress) {
        let deadline = Instant::now() + Duration::from_secs(2);
        for _ in 0..120 {
            let running = progress.status == TestStatus::Running;
            if let Err(failure) = self.accept(host, progress).await {
                self.fail(failure);
                return;
            }
            if !running {
                return;
            }
            if Instant::now() >= deadline {
                break;
            }
            let outcome = host.step();
            self.collect(host);
            if let Err(error) = outcome {
                self.fail(TestFailure::new(FailureKind::Teardown, error.to_string()));
                return;
            }
            progress = match managed::poll(host, self.frames, self.fixed_ticks) {
                Ok(progress) => progress,
                Err(error) => {
                    self.fail(TestFailure::new(FailureKind::Teardown, error.to_string()));
                    return;
                }
            };
        }
        self.fail(TestFailure::new(
            FailureKind::Teardown,
            "managed cleanup exceeded 120 frames or two seconds",
        ));
    }

    fn fail(&mut self, mut failure: TestFailure) {
        failure.frame.get_or_insert(self.frames);
        failure.fixed_tick.get_or_insert(self.fixed_ticks);
        failure.source.get_or_insert_with(|| self.descriptor.source.clone());
        if !self.failures.contains(&failure) {
            self.failures.push(failure);
        }
        self.status = TestStatus::Failed;
    }

    fn poll(&self, host: &mut dyn Host) -> Result<TestProgress, String> {
        match self.descriptor.language {
            #[cfg(feature = "native")]
            TestLanguage::Rust => {
                let state = native::snapshot().ok_or_else(|| "native test state was lost".to_owned())?;
                Ok(TestProgress {
                    status: state.status,
                    frames: state.frames,
                    fixed_ticks: state.fixed_ticks,
                    failures: state.failures,
                    commands: native::drain_commands(),
                    logs: Vec::new(),
                })
            }
            TestLanguage::Csharp => {
                managed::poll(host, self.frames, self.fixed_ticks).map_err(|error| error.to_string())
            }
            #[cfg(not(feature = "native"))]
            TestLanguage::Rust => Err("this test host has no native script runtime".into()),
        }
    }

    async fn accept(&mut self, host: &mut dyn Host, progress: TestProgress) -> Result<(), TestFailure> {
        self.status = if self.failures.is_empty() {
            progress.status
        } else {
            TestStatus::Failed
        };
        for failure in progress.failures {
            self.fail(failure);
        }
        for command in progress.commands {
            if let acacia_test::TestCommand::CaptureFrame { name, compare, source } = command {
                let outcome = host
                    .capture_frame()
                    .await
                    .and_then(|pixels| self.evidence.capture_image(&name, &pixels, compare));
                if let Err(mut failure) = outcome {
                    failure.source = source;
                    self.fail(failure);
                }
            } else if let acacia_test::TestCommand::UI { target, action, source } = command {
                if let Err(mut failure) = host.execute_ui(&self.aliases, &target, action) {
                    failure.source = source;
                    self.fail(failure);
                }
            } else if let acacia_test::TestCommand::Window { ref source, .. } = command {
                if let Err(mut failure) = host.queue_input(&command) {
                    failure.source = source.clone();
                    self.fail(failure);
                }
            } else if crate::evidence::is_input(&command) {
                host.queue_input(&command)?;
            } else {
                self.evidence
                    .accept(command, self.frames, self.fixed_ticks)
                    .map_err(|error| TestFailure::assertion(error.to_string()))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/session.rs"]
mod tests;

#[cfg(all(test, feature = "native"))]
#[path = "tests/session_faults.rs"]
mod fault_tests;

pub async fn shutdown(host: &mut dyn Host, session: Option<crate::TestSession>) -> Result<(), TestFailure> {
    use acacia_test::FailureKind;
    let mut failures = if let Some(session) = session {
        session
            .finish(host, true)
            .await
            .failures
            .into_iter()
            .filter(|failure| failure.kind != FailureKind::Canceled)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    if let Err(error) = host.shutdown() {
        failures.push(TestFailure::new(FailureKind::Teardown, error.to_string()));
    }
    #[cfg(feature = "native")]
    {
        failures.extend(acacia_test::native::drain_gameplay_faults());
        if let Err(failure) = acacia_test::native::clear() {
            failures.push(failure);
        }
        acacia_test::native::clear_gameplay_fault_observer();
    }
    if failures.is_empty() {
        return Ok(());
    }
    // The shutdown wire has one failure slot. Preserve each original kind and
    // diagnostic in its message while classifying the failed cleanup as teardown.
    let message = failures
        .iter()
        .map(|failure| format!("{:?}: {}", failure.kind, failure.message))
        .collect::<Vec<_>>()
        .join("; ");
    let mut failure = failures[0].clone();
    acacia_test::engine::set_failure_actual(&mut failure, Some(serde_json::json!({ "failures": failures })));
    failure.kind = FailureKind::Teardown;
    failure.message = message;
    Err(failure)
}
