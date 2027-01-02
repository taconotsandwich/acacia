use std::{collections::BTreeMap, path::Path, time::Duration};
use web_time::Instant;

use acacia_script_host::reference::NodeId;
#[cfg(feature = "native")]
use acacia_test::native;
use acacia_test::{
    FailureKind, Measurement, TestCommand, TestDescriptor, TestFailure, TestInstanceEvent, TestLanguage, TestProgress,
    TestResult, TestStatus,
    engine::{Heap, MeasurementWindow},
};

use crate::{Host, evidence::Evidence, managed};

/// Injectable timing, heap-counter, and RSS probes for [`TestSession`].
/// Production sessions use the wall clock, `ProcessCountingAllocator` counters,
/// and OS peak RSS; tests override them with a fake clock and counter probes.
pub struct MeasurementProbes {
    allocations_measured: bool,
    frame_ms: Box<dyn FnMut(Duration) -> f64 + Send>,
    snapshot_allocations: Box<dyn FnMut() -> Heap + Send>,
    read_peak_rss: Box<dyn FnMut() -> Option<u64> + Send>,
}

impl Default for MeasurementProbes {
    fn default() -> Self {
        Self {
            allocations_measured: acacia_test::engine::ProcessCountingAllocator::is_installed(),
            frame_ms: Box::new(|elapsed| elapsed.as_secs_f64() * 1_000.0),
            snapshot_allocations: Box::new(Heap::now),
            read_peak_rss: Box::new(acacia_test::engine::read_peak_rss_bytes),
        }
    }
}

impl MeasurementProbes {
    pub fn new(
        frame_ms: impl FnMut(Duration) -> f64 + Send + 'static,
        snapshot_allocations: impl FnMut() -> Heap + Send + 'static,
        read_peak_rss: impl FnMut() -> Option<u64> + Send + 'static,
    ) -> Self {
        Self {
            allocations_measured: true,
            frame_ms: Box::new(frame_ms),
            snapshot_allocations: Box::new(snapshot_allocations),
            read_peak_rss: Box::new(read_peak_rss),
        }
    }

    pub fn with_allocations_measured(mut self, measured: bool) -> Self {
        self.allocations_measured = measured;
        self
    }
}

pub struct TestSession {
    descriptor: TestDescriptor,
    /// When the first frame began, so loading doesn't count against the case's time limit.
    started: Option<Instant>,
    frames: u64,
    fixed_ticks: u64,
    status: TestStatus,
    failures: Vec<TestFailure>,
    measurements: Vec<Measurement>,
    active_measurement: Option<MeasurementWindow>,
    measurement_probes: MeasurementProbes,
    evidence: Evidence,
    aliases: BTreeMap<String, NodeId>,
    /// What the test asked of the games beside it since the last progress.
    for_runner: Vec<TestCommand>,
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
            measurements: Vec::new(),
            active_measurement: None,
            measurement_probes: MeasurementProbes::default(),
            evidence,
            aliases,
            for_runner: Vec::new(),
        }
    }

    pub fn with_measurement_probes(mut self, probes: MeasurementProbes) -> Self {
        self.measurement_probes = probes;
        self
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
            commands: std::mem::take(&mut self.for_runner),
            logs: self.evidence.drain_logs(),
        }
    }

    /// Give the test what its runner told of the games beside it, then
    /// [`advance`](Self::advance). The time limit of the test does not count
    /// `paused`, which the runner spent on what the test asked of it.
    pub async fn advance_instances(
        &mut self,
        host: &mut dyn Host,
        events: Vec<TestInstanceEvent>,
        paused: Duration,
    ) -> TestProgress {
        if let Some(started) = &mut self.started {
            *started += paused;
        }
        if self.status == TestStatus::Running
            && let Err(failure) = self.deliver_instances(host, events).await
        {
            self.fail(failure);
        }
        self.advance(host).await
    }

    async fn deliver_instances(
        &mut self,
        host: &mut dyn Host,
        events: Vec<TestInstanceEvent>,
    ) -> Result<(), TestFailure> {
        if events.is_empty() {
            return Ok(());
        }
        match self.descriptor.language {
            #[cfg(feature = "native")]
            TestLanguage::Rust => {
                native::deliver_instances(events);
                Ok(())
            }
            #[cfg(not(feature = "native"))]
            TestLanguage::Rust => Ok(()),
            TestLanguage::Csharp => {
                let progress = managed::deliver_instances(host, &events, self.frames, self.fixed_ticks)
                    .map_err(|error| TestFailure::new(FailureKind::Script, error.to_string()))?;
                self.accept(host, progress).await
            }
        }
    }

    pub async fn advance(&mut self, host: &mut dyn Host) -> TestProgress {
        if self.status == TestStatus::Running {
            let elapsed = self.started.get_or_insert_with(Instant::now).elapsed();
            let (max_frames, timeout) = (
                self.descriptor.options.max_frames,
                self.descriptor.options.timeout_milliseconds,
            );
            if self.frames >= u64::from(max_frames) {
                self.fail(TestFailure::new(
                    FailureKind::Timeout,
                    format!("test exceeded its budget of {max_frames} frames"),
                ));
            } else if elapsed >= Duration::from_millis(u64::from(timeout)) {
                self.fail(TestFailure::new(
                    FailureKind::Timeout,
                    format!("test exceeded its time budget of {timeout} ms"),
                ));
            } else {
                let outcome = self.step_host(host);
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
            let commands = native::drain_commands();
            for command in commands.into_iter().filter(|command| !command.is_for_runner()) {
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
        if let Some(window) = self.active_measurement.take() {
            if window.is_complete() {
                self.finalize_measurement(window);
            } else if !cancel && self.failures.is_empty() {
                self.fail(TestFailure::new(
                    FailureKind::Script,
                    format!(
                        "measurement '{}' did not complete all {} sample frames before the test ended",
                        window.name(),
                        window.sample_frames()
                    ),
                ));
            }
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
            measurements: self.measurements,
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
            if command.is_for_runner() {
                self.for_runner.push(command);
            } else if let acacia_test::TestCommand::CaptureFrame { name, compare, source } = command {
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
            } else if let acacia_test::TestCommand::BeginMeasure {
                name,
                options,
                budget,
                source,
            } = command
            {
                if self
                    .active_measurement
                    .as_ref()
                    .is_some_and(MeasurementWindow::is_complete)
                    && let Some(window) = self.active_measurement.take()
                {
                    self.finalize_measurement(window);
                }
                if let Some(active) = &self.active_measurement {
                    let mut failure = TestFailure::new(
                        FailureKind::Script,
                        format!(
                            "measurement '{name}' cannot start while '{}' is still active",
                            active.name()
                        ),
                    );
                    failure.source = source;
                    self.fail(failure);
                } else {
                    match MeasurementWindow::new(
                        name,
                        options,
                        budget,
                        source.clone(),
                        self.measurement_probes.allocations_measured,
                    ) {
                        Ok(window) => self.active_measurement = Some(window),
                        Err(mut failure) => {
                            failure.source = source;
                            self.fail(failure);
                        }
                    }
                }
            } else if let acacia_test::TestCommand::EndMeasure {
                name,
                managed_allocated_bytes,
            } = command
            {
                let mismatch = match &mut self.active_measurement {
                    Some(active) if active.name() != name => Some(format!(
                        "end_measure for '{name}' does not match active measurement '{}'",
                        active.name()
                    )),
                    Some(active) => {
                        if let Some(bytes) = managed_allocated_bytes {
                            active.set_managed_allocated_bytes(bytes);
                        }
                        None
                    }
                    None => Some(format!("end_measure for '{name}' received with no active measurement")),
                };
                if let Some(message) = mismatch {
                    self.fail(TestFailure::new(FailureKind::Script, message));
                } else if self
                    .active_measurement
                    .as_ref()
                    .is_some_and(MeasurementWindow::is_complete)
                    && let Some(window) = self.active_measurement.take()
                {
                    self.finalize_measurement(window);
                }
            } else if crate::evidence::is_input(&command) {
                host.queue_input(&command)?;
            } else {
                self.evidence
                    .accept(command, self.frames, self.fixed_ticks)
                    .map_err(|error| TestFailure::assertion(error.to_string()))?;
            }
        }
        if self
            .active_measurement
            .as_ref()
            .is_some_and(MeasurementWindow::is_complete)
            && let Some(window) = self.active_measurement.take()
        {
            self.finalize_measurement(window);
        }
        Ok(())
    }

    fn step_host(&mut self, host: &mut dyn Host) -> Result<(), crate::HostError> {
        let Some(window) = self.active_measurement.as_mut() else {
            return host.step();
        };
        if window.is_complete() {
            return host.step();
        }
        if window.is_warming_up() {
            let outcome = host.step();
            window.record_warmup_frame();
            return outcome;
        }
        window.record_window_start_rss(&mut self.measurement_probes.read_peak_rss);
        let before = (self.measurement_probes.snapshot_allocations)();
        let started = Instant::now();
        let outcome = host.step();
        let elapsed_ms = (self.measurement_probes.frame_ms)(started.elapsed());
        let after = (self.measurement_probes.snapshot_allocations)();
        let read_rss = &mut self.measurement_probes.read_peak_rss;
        window.record_sample_frame(elapsed_ms, before, after, read_rss);
        outcome
    }

    fn finalize_measurement(&mut self, window: MeasurementWindow) {
        match window.finish() {
            Ok((measurement, budget_failure)) => {
                self.measurements.push(measurement);
                if let Some(failure) = budget_failure {
                    self.fail(failure);
                }
            }
            Err(failure) => self.fail(failure),
        }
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
