use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicU64, Ordering},
};

use acacia_test::{
    FailureKind, MeasureBudget, MeasureOptions, SourceLocation, TestCommand, TestDescriptor, TestFailure, TestLanguage,
    TestOptions, TestStatus,
    engine::{Heap, ProcessCountingAllocator},
};

use crate::{CaptureFuture, Host, HostError, MeasurementProbes, TestSession, evidence::Evidence};

#[global_allocator]
static TEST_ALLOCATOR: ProcessCountingAllocator = ProcessCountingAllocator;

struct ScriptedHost {
    frame: u64,
    warmup_alloc_bytes: usize,
    sample_alloc_bytes: usize,
    warmup_frames: u32,
    total_frames: u64,
    commands_by_frame: BTreeMap<u64, Vec<TestCommand>>,
    retained: Vec<Vec<u8>>,
    synthetic_allocs: Option<Arc<(AtomicU64, AtomicU64)>>,
}

impl Host for ScriptedHost {
    fn capture_frame(&mut self) -> CaptureFuture<'_> {
        Box::pin(async { Err(TestFailure::new(FailureKind::Capability, "no rendering")) })
    }

    fn execute_ui(
        &mut self,
        _: &BTreeMap<String, acacia_script_host::reference::NodeId>,
        _: &acacia_test::UITestTarget,
        _: acacia_test::UITestAction,
    ) -> Result<(), TestFailure> {
        Err(TestFailure::new(FailureKind::Capability, "no UI"))
    }

    fn step(&mut self) -> Result<(), HostError> {
        self.frame += 1;
        let bytes = if self.frame <= u64::from(self.warmup_frames) {
            self.warmup_alloc_bytes
        } else {
            self.sample_alloc_bytes
        };
        if bytes > 0 {
            if let Some(counters) = &self.synthetic_allocs {
                counters.0.fetch_add(1, Ordering::Relaxed);
                counters.1.fetch_add(bytes as u64, Ordering::Relaxed);
            } else {
                let block = vec![0xABu8; bytes];
                std::hint::black_box(&block);
                self.retained.push(block);
            }
        }
        Ok(())
    }

    fn clock(&self) -> (u64, u64) {
        (self.frame, self.frame)
    }

    fn shutdown(&mut self) -> Result<(), HostError> {
        self.retained.clear();
        Ok(())
    }

    fn is_active(&self) -> bool {
        true
    }

    fn capture_logs(&mut self) {}

    fn queue_input(&mut self, _: &TestCommand) -> Result<(), TestFailure> {
        Err(TestFailure::new(FailureKind::Capability, "no input"))
    }

    fn dispatch_managed(&mut self, request: serde_json::Value) -> Result<String, HostError> {
        let frame = if request["op"] == "start" { 0 } else { self.frame };
        let commands = self.commands_by_frame.remove(&frame).unwrap_or_default();
        let status = if frame >= self.total_frames {
            "passed"
        } else {
            "running"
        };
        Ok(serde_json::json!({ "status": status, "commands": commands }).to_string())
    }
}

fn descriptor() -> TestDescriptor {
    TestDescriptor {
        id: "Perf.Window".into(),
        name: "Window".into(),
        language: TestLanguage::Csharp,
        source: SourceLocation {
            file: "tests/Perf.cs".into(),
            line: 12,
        },
        options: TestOptions {
            max_frames: 64,
            ..TestOptions::default()
        },
        covers: Vec::new(),
        parameters: Vec::new(),
    }
}

#[test]
fn counting_allocator_excludes_warmup_counts_exact_allocs_and_reads_rss_once() {
    assert!(ProcessCountingAllocator::is_installed());
    let directory = tempfile::tempdir().unwrap();
    let evidence = Evidence::new(directory.path().join("run"), directory.path(), "perf", false).unwrap();
    let mut fake_ms = VecDeque::from([12.0, 4.0, 8.0, 6.0]);
    let rss_marks = [32 * 1024 * 1024, 33 * 1024 * 1024];
    let rss_reads = Arc::new(AtomicU32::new(0));
    let rss_counter = Arc::clone(&rss_reads);
    let synthetic_allocs = Arc::new((AtomicU64::new(0), AtomicU64::new(0)));
    let alloc_reader = Arc::clone(&synthetic_allocs);
    let probes = MeasurementProbes::new(
        move |_| fake_ms.pop_front().expect("fake frame duration"),
        move || {
            Heap::from_counts(
                alloc_reader.0.load(Ordering::Relaxed),
                alloc_reader.1.load(Ordering::Relaxed),
            )
        },
        move || {
            let idx = rss_counter.fetch_add(1, Ordering::Relaxed) as usize;
            Some(rss_marks[idx])
        },
    );
    let mut commands = BTreeMap::new();
    commands.insert(
        0,
        vec![TestCommand::BeginMeasure {
            name: "combat.frame".into(),
            options: MeasureOptions {
                warmup_frames: 2,
                sample_frames: 4,
            },
            budget: Some(MeasureBudget {
                max_median_frame_ms: Some(10.0),
                max_p95_frame_ms: Some(15.0),
                max_allocations_per_frame: Some(1),
                max_allocated_bytes_per_frame: Some(1024),
                max_peak_rss_growth_bytes: Some(2 * 1024 * 1024),
                max_managed_allocated_bytes_per_frame: Some(512),
            }),
            source: Some(SourceLocation {
                file: "tests/Perf.cs".into(),
                line: 25,
            }),
        }],
    );
    commands.insert(
        6,
        vec![TestCommand::EndMeasure {
            name: "combat.frame".into(),
            managed_allocated_bytes: Some(2048),
        }],
    );
    let mut host = ScriptedHost {
        frame: 0,
        // Warm-up frames allocate far beyond the budget and must not be counted.
        warmup_alloc_bytes: 256 * 1024,
        sample_alloc_bytes: 1024,
        warmup_frames: 2,
        total_frames: 6,
        commands_by_frame: commands,
        retained: Vec::with_capacity(8),
        synthetic_allocs: Some(synthetic_allocs),
    };
    let mut session = TestSession::new(descriptor(), evidence, BTreeMap::new()).with_measurement_probes(probes);
    pollster::block_on(session.start_managed(&mut host, None)).unwrap();
    while pollster::block_on(session.advance(&mut host)).status == TestStatus::Running {}
    let result = pollster::block_on(session.finish(&mut host, false));
    assert_eq!(result.status, TestStatus::Passed, "{:?}", result.failures);
    assert_eq!(
        rss_reads.load(Ordering::Relaxed),
        2,
        "RSS mark read at window start and end, not per frame"
    );
    assert_eq!(result.measurements.len(), 1);
    let measurement = &result.measurements[0];
    assert_eq!(measurement.name, "combat.frame");
    assert_eq!(measurement.sample_frames, 4);
    assert_eq!(measurement.min_frame_ms, 4.0);
    assert_eq!(measurement.median_frame_ms, 7.0);
    assert_eq!(measurement.p95_frame_ms, 12.0);
    assert_eq!(measurement.max_frame_ms, 12.0);
    assert_eq!(measurement.allocations_per_frame, Some(1));
    assert_eq!(measurement.allocated_bytes_per_frame, Some(1024));
    assert_eq!(measurement.peak_rss_growth_bytes, Some(1024 * 1024));
    assert_eq!(measurement.managed_allocated_bytes_per_frame, Some(512));
}

#[test]
fn budget_violation_records_measurement_and_names_measured_limit_and_frames() {
    let directory = tempfile::tempdir().unwrap();
    let evidence = Evidence::new(directory.path().join("run"), directory.path(), "budget", false).unwrap();
    let mut fake_ms = VecDeque::from([20.0, 22.0, 24.0]);
    let probes = MeasurementProbes::new(
        move |_| fake_ms.pop_front().expect("fake frame duration"),
        Heap::default,
        || Some(16_777_216),
    );
    let mut commands = BTreeMap::new();
    commands.insert(
        0,
        vec![TestCommand::BeginMeasure {
            name: "slow.frame".into(),
            options: MeasureOptions {
                warmup_frames: 1,
                sample_frames: 3,
            },
            budget: Some(MeasureBudget {
                max_median_frame_ms: Some(16.0),
                ..Default::default()
            }),
            source: Some(SourceLocation {
                file: "tests/Perf.cs".into(),
                line: 40,
            }),
        }],
    );
    let mut host = ScriptedHost {
        frame: 0,
        warmup_alloc_bytes: 0,
        sample_alloc_bytes: 0,
        warmup_frames: 1,
        total_frames: 4,
        commands_by_frame: commands,
        retained: Vec::new(),
        synthetic_allocs: None,
    };
    let mut session = TestSession::new(descriptor(), evidence, BTreeMap::new()).with_measurement_probes(probes);
    pollster::block_on(session.start_managed(&mut host, None)).unwrap();
    while pollster::block_on(session.advance(&mut host)).status == TestStatus::Running {}
    let result = pollster::block_on(session.finish(&mut host, false));
    assert_eq!(result.status, TestStatus::Failed);
    assert_eq!(result.measurements.len(), 1);
    assert_eq!(result.measurements[0].median_frame_ms, 22.0);
    assert_eq!(result.failures.len(), 1);
    let failure = &result.failures[0];
    assert_eq!(failure.kind, FailureKind::Assertion);
    assert!(failure.message.contains("22.000"), "{}", failure.message);
    assert!(failure.message.contains("16.000"), "{}", failure.message);
    assert!(failure.message.contains("3 frames"), "{}", failure.message);
    assert_eq!(failure.source.as_ref().unwrap().line, 40);
}

#[test]
fn allocation_budget_fails_exactly_on_live_heap_allocations() {
    const MARKER: &str = "ACACIA_LIVE_ALLOC_BUDGET_CHILD_OK";
    if std::env::var_os("ACACIA_TEST_LIVE_ALLOC_BUDGET_CHILD").is_some() {
        assert!(ProcessCountingAllocator::is_installed());
        let before = Heap::now();
        let probe_block = vec![0xCDu8; 4096];
        std::hint::black_box(&probe_block);
        let during = Heap::now();
        assert!(during.allocations > before.allocations);
        assert!(during.allocated_bytes >= before.allocated_bytes + 4096);
        drop(probe_block);
        let after = Heap::now();
        assert!(after.held() < during.held() || after.held_bytes() < during.held_bytes());

        let directory = tempfile::tempdir().unwrap();
        let evidence = Evidence::new(directory.path().join("run"), directory.path(), "alloc", false).unwrap();
        let mut fake_ms = VecDeque::from([1.0, 1.0, 1.0]);
        let probes = MeasurementProbes::new(
            move |_| fake_ms.pop_front().expect("fake frame duration"),
            Heap::now,
            || Some(8_388_608),
        );
        let mut commands = BTreeMap::new();
        commands.insert(
            0,
            vec![TestCommand::BeginMeasure {
                name: "alloc.budget".into(),
                options: MeasureOptions {
                    warmup_frames: 0,
                    sample_frames: 3,
                },
                budget: Some(MeasureBudget {
                    max_allocated_bytes_per_frame: Some(512),
                    ..Default::default()
                }),
                source: None,
            }],
        );
        let mut host = ScriptedHost {
            frame: 0,
            warmup_alloc_bytes: 0,
            sample_alloc_bytes: 2048,
            warmup_frames: 0,
            total_frames: 3,
            commands_by_frame: commands,
            retained: Vec::with_capacity(4),
            synthetic_allocs: None,
        };
        let mut session = TestSession::new(descriptor(), evidence, BTreeMap::new()).with_measurement_probes(probes);
        pollster::block_on(session.start_managed(&mut host, None)).unwrap();
        while pollster::block_on(session.advance(&mut host)).status == TestStatus::Running {}
        let result = pollster::block_on(session.finish(&mut host, false));
        assert_eq!(result.status, TestStatus::Failed);
        let failure = &result.failures[0];
        assert_eq!(failure.kind, FailureKind::Assertion);
        assert!(
            failure.message.contains("max_allocated_bytes_per_frame"),
            "{}",
            failure.message
        );
        assert!(failure.message.contains("512"), "{}", failure.message);
        assert!(failure.message.contains("3 frames"), "{}", failure.message);
        println!("{MARKER}");
        std::process::exit(0);
    }

    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .env("ACACIA_TEST_LIVE_ALLOC_BUDGET_CHILD", "1")
        .args([
            "--exact",
            "--test-threads=1",
            "--nocapture",
            "allocator_tests::allocation_budget_fails_exactly_on_live_heap_allocations",
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains(MARKER),
        "child failed or ran 0 tests ({}):\n{stdout}\n{stderr}",
        output.status
    );
}

#[test]
fn unmeasured_allocations_fail_allocation_budget_through_test_session() {
    let directory = tempfile::tempdir().unwrap();
    let evidence = Evidence::new(directory.path().join("run"), directory.path(), "unmeasured", false).unwrap();
    let mut fake_ms = VecDeque::from([2.0, 2.0]);
    let probes = MeasurementProbes::new(
        move |_| fake_ms.pop_front().expect("fake frame duration"),
        Heap::default,
        || Some(8_388_608),
    )
    .with_allocations_measured(false);
    let mut commands = BTreeMap::new();
    commands.insert(
        0,
        vec![TestCommand::BeginMeasure {
            name: "alloc.unmeasured".into(),
            options: MeasureOptions {
                warmup_frames: 0,
                sample_frames: 2,
            },
            budget: Some(MeasureBudget {
                max_allocations_per_frame: Some(0),
                ..Default::default()
            }),
            source: None,
        }],
    );
    let mut host = ScriptedHost {
        frame: 0,
        warmup_alloc_bytes: 0,
        sample_alloc_bytes: 0,
        warmup_frames: 0,
        total_frames: 2,
        commands_by_frame: commands,
        retained: Vec::new(),
        synthetic_allocs: None,
    };
    let mut session = TestSession::new(descriptor(), evidence, BTreeMap::new()).with_measurement_probes(probes);
    pollster::block_on(session.start_managed(&mut host, None)).unwrap();
    while pollster::block_on(session.advance(&mut host)).status == TestStatus::Running {}
    let result = pollster::block_on(session.finish(&mut host, false));
    assert_eq!(result.status, TestStatus::Failed);
    assert_eq!(result.measurements.len(), 1);
    assert_eq!(result.measurements[0].allocations_per_frame, None);
    assert_eq!(result.measurements[0].allocated_bytes_per_frame, None);
    let failure = &result.failures[0];
    assert_eq!(failure.kind, FailureKind::Assertion);
    assert!(
        failure.message.contains("not measured") && failure.message.contains("max_allocations_per_frame"),
        "{}",
        failure.message
    );
}

#[test]
fn omitted_allocator_reason_names_plugin_crate_and_file_in_budget_failure() {
    const MARKER: &str = "ACACIA_OMISSION_REASON_CHILD_OK";
    if std::env::var_os("ACACIA_TEST_OMISSION_REASON_CHILD").is_some() {
        ProcessCountingAllocator::record_omission_reason(
            "plugin crate 'custom_alloc' matched #[global_allocator] in src/alloc.rs \
             (the build scans plugin sources without evaluating #[cfg] attributes)",
        );
        let directory = tempfile::tempdir().unwrap();
        let evidence = Evidence::new(directory.path().join("run"), directory.path(), "omitted", false).unwrap();
        let mut fake_ms = VecDeque::from([1.0, 1.0]);
        let probes = MeasurementProbes::new(
            move |_| fake_ms.pop_front().expect("fake frame duration"),
            Heap::default,
            || Some(8_388_608),
        )
        .with_allocations_measured(false);
        let mut commands = BTreeMap::new();
        commands.insert(
            0,
            vec![TestCommand::BeginMeasure {
                name: "alloc.omitted".into(),
                options: MeasureOptions {
                    warmup_frames: 0,
                    sample_frames: 2,
                },
                budget: Some(MeasureBudget {
                    max_allocated_bytes_per_frame: Some(0),
                    ..Default::default()
                }),
                source: None,
            }],
        );
        let mut host = ScriptedHost {
            frame: 0,
            warmup_alloc_bytes: 0,
            sample_alloc_bytes: 0,
            warmup_frames: 0,
            total_frames: 2,
            commands_by_frame: commands,
            retained: Vec::new(),
            synthetic_allocs: None,
        };
        let mut session = TestSession::new(descriptor(), evidence, BTreeMap::new()).with_measurement_probes(probes);
        pollster::block_on(session.start_managed(&mut host, None)).unwrap();
        while pollster::block_on(session.advance(&mut host)).status == TestStatus::Running {}
        let result = pollster::block_on(session.finish(&mut host, false));
        assert_eq!(result.status, TestStatus::Failed);
        let message = &result.failures[0].message;
        assert!(
            message.contains("not measured") && message.contains("custom_alloc") && message.contains("src/alloc.rs"),
            "{message}"
        );
        println!("{MARKER}");
        std::process::exit(0);
    }

    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .env("ACACIA_TEST_OMISSION_REASON_CHILD", "1")
        .args([
            "--exact",
            "--test-threads=1",
            "--nocapture",
            "allocator_tests::omitted_allocator_reason_names_plugin_crate_and_file_in_budget_failure",
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains(MARKER),
        "child failed or ran 0 tests ({}):\n{stdout}\n{stderr}",
        output.status
    );
}

/// Proxy check verifying that the Cargo dependency graphs and entry sources of
/// `acacia-runtime`, `acacia-editor-app`, and `acacia-play-child` (without
/// `project-tests`) do not pull in test crates. Generated-source tests in
/// `acacia-project` and `acacia-build` directly prove that generated shipped
/// player and editor Play images omit `#[global_allocator]`.
#[test]
fn runtime_editor_and_play_child_graphs_do_not_depend_on_test_crates() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(|crates| crates.parent())
        .expect("crate lives under crates/");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());

    let cases: &[(&str, &[&str])] = &[
        (
            "shipped player (acacia-runtime)",
            &[
                "tree",
                "--locked",
                "--edges",
                "normal",
                "--prefix",
                "none",
                "--format",
                "{p}",
                "-p",
                "acacia-runtime",
                "--no-default-features",
                "--features",
                "application",
            ],
        ),
        (
            "editor (acacia-editor-app)",
            &[
                "tree",
                "--locked",
                "--edges",
                "normal",
                "--prefix",
                "none",
                "--format",
                "{p}",
                "-p",
                "acacia-editor-app",
                "--no-default-features",
                "--features",
                "editor-package-acacia-editor",
            ],
        ),
        (
            "editor play child without project-tests (acacia-play-child)",
            &[
                "tree",
                "--locked",
                "--edges",
                "normal",
                "--prefix",
                "none",
                "--format",
                "{p}",
                "-p",
                "acacia-play-child",
                "--no-default-features",
                "--features",
                "play-backend",
            ],
        ),
    ];

    for (label, args) in cases {
        let output = std::process::Command::new(&cargo)
            .current_dir(workspace_root)
            .args(*args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{label} cargo tree failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let tree = String::from_utf8(output.stdout).unwrap();
        for forbidden in ["acacia-test-host ", "acacia-test "] {
            assert!(
                !tree.lines().any(|line| line.starts_with(forbidden)),
                "{label} must not link {forbidden}, which carries the counting allocator"
            );
        }
    }

    // Confirm neither the runtime binary nor the editor play child binary
    // installs a global counting allocator in its source entry points.
    for entry in [
        "crates/acacia-runtime/src/main.rs",
        "crates/acacia-play-child/src/main.rs",
        "crates/acacia-editor-app/src/lib.rs",
    ] {
        let source = std::fs::read_to_string(workspace_root.join(entry)).unwrap();
        assert!(
            !source.contains("ProcessCountingAllocator") && !source.contains("global_allocator"),
            "{entry} must not install the counting allocator"
        );
    }
}

#[cfg(all(feature = "player", feature = "native"))]
mod real_worker_end_to_end {
    use std::collections::BTreeMap;
    use std::sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    };

    use acacia_script_host::ctx::ScriptCtx;
    use acacia_test::{
        MeasureBudget, MeasureOptions, TestHost, TestPresentation, TestResult, TestStatus, acacia_test,
        native::{self, Measure, ScriptTest, TestContext, TestStep},
    };

    use crate::{TestSession, evidence::Evidence};

    #[acacia_test(max_frames = 32)]
    #[derive(Default)]
    struct RealMeasureCase {
        measured: bool,
    }

    impl ScriptTest for RealMeasureCase {
        fn resume(
            &mut self,
            _: &mut ScriptCtx<'_>,
            test: &mut TestContext,
        ) -> Result<TestStep, acacia_test::TestFailure> {
            if !self.measured {
                self.measured = true;
                return Measure::frames(
                    test,
                    "real.steady",
                    MeasureOptions {
                        warmup_frames: 2,
                        sample_frames: 4,
                    },
                    Some(MeasureBudget {
                        max_allocated_bytes_per_frame: Some(128 * 1024),
                        ..Default::default()
                    }),
                );
            }
            Ok(TestStep::Complete)
        }
    }

    #[test]
    fn real_native_worker_measures_frames_excludes_warmup_and_roundtrips_test_result() {
        const MARKER: &str = "ACACIA_REAL_MEASURE_WORKER_OK";
        if std::env::var_os("ACACIA_TEST_REAL_MEASURE_WORKER").is_some() {
            let directory = tempfile::tempdir().unwrap();
            let mut descriptor = native::discover()
                .unwrap()
                .into_iter()
                .find(|test| test.name == "RealMeasureCase")
                .unwrap();
            descriptor.options.host = TestHost::Player;
            descriptor.options.presentation = TestPresentation::Headless;
            let evidence =
                Evidence::new(directory.path().join("run"), directory.path(), &descriptor.id, false).unwrap();
            let mut app = acacia_app::App::new();
            app.add_plugins(acacia_app::DefaultPlugins);
            evidence.install(&mut app);
            acacia_runtime::NativeScriptHost::wire(&mut app).unwrap();
            let step_counter = Arc::new(AtomicU32::new(0));
            let steps = Arc::clone(&step_counter);
            // Frame 1 resumes RealMeasureCase (enqueuing BeginMeasure).
            // Frames 2..=3 are warm-up (allocate 512 KiB each -> must be excluded!).
            // Frames 4..=7 are measured (allocate 4 KiB each -> counted!).
            app.add_system(acacia_ecs::Phase::Update, move || {
                let frame = steps.fetch_add(1, Ordering::Relaxed) + 1;
                if matches!(frame, 2 | 3) {
                    let warmup_block = vec![0xAAu8; 512 * 1024];
                    std::hint::black_box(warmup_block);
                } else if (4..=7).contains(&frame) {
                    let sample_block = vec![0xBBu8; 4096];
                    std::hint::black_box(sample_block);
                }
            });
            native::begin(&descriptor.id, BTreeMap::new(), descriptor.options.clone()).unwrap();
            crate::runtime_host::append_driver(&mut app.world);
            acacia_runtime::NativeScriptHost::attach_authored(&mut app).unwrap();
            let mut host = crate::runtime_host::ApplicationHost::new(
                app,
                acacia_app::ControlledClock {
                    frame_delta: descriptor.options.frame_delta,
                    fixed_delta: descriptor.options.fixed_delta,
                },
                descriptor.options.presentation,
            )
            .unwrap();
            let mut session = TestSession::new(descriptor, evidence, BTreeMap::new());
            while pollster::block_on(session.advance(&mut host)).status == TestStatus::Running {}
            let result = pollster::block_on(session.finish(&mut host, false));
            assert_eq!(result.status, TestStatus::Passed, "{:?}", result.failures);
            assert_eq!(result.measurements.len(), 1);
            let measurement = &result.measurements[0];
            assert_eq!(measurement.name, "real.steady");
            assert_eq!(measurement.sample_frames, 4);
            assert!(
                measurement.allocations_per_frame.is_some_and(|count| count >= 1),
                "{measurement:?}"
            );
            assert!(
                measurement
                    .allocated_bytes_per_frame
                    .is_some_and(|bytes| (4096..=128 * 1024).contains(&bytes)),
                "expected sample allocations (~4 KiB) without 512 KiB warm-up leak: {measurement:?}"
            );
            assert!(measurement.peak_rss_growth_bytes.is_some(), "{measurement:?}");

            let results_path = directory.path().join("result_roundtrip.json");
            let json = serde_json::to_vec_pretty(&result).unwrap();
            std::fs::write(&results_path, &json).unwrap();
            let decoded: TestResult = serde_json::from_slice(&std::fs::read(&results_path).unwrap()).unwrap();
            assert_eq!(decoded.measurements.len(), 1);
            let roundtripped = &decoded.measurements[0];
            assert_eq!(roundtripped.name, measurement.name);
            assert_eq!(roundtripped.sample_frames, measurement.sample_frames);
            assert_eq!(roundtripped.allocations_per_frame, measurement.allocations_per_frame);
            assert_eq!(
                roundtripped.allocated_bytes_per_frame,
                measurement.allocated_bytes_per_frame
            );
            assert_eq!(roundtripped.peak_rss_growth_bytes, measurement.peak_rss_growth_bytes);
            assert_eq!(
                roundtripped.managed_allocated_bytes_per_frame,
                measurement.managed_allocated_bytes_per_frame
            );
            assert!((roundtripped.median_frame_ms - measurement.median_frame_ms).abs() < 1e-12);
            println!("{MARKER}");
            std::process::exit(0);
        }

        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .env("ACACIA_TEST_REAL_MEASURE_WORKER", "1")
            .args([
                "--exact",
                "--test-threads=1",
                "--nocapture",
                concat!(
                    "allocator_tests::real_worker_end_to_end::",
                    "real_native_worker_measures_frames_excludes_warmup_and_roundtrips_test_result"
                ),
            ])
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success() && stdout.contains(MARKER),
            "child failed or ran 0 tests ({}):\n{stdout}\n{stderr}",
            output.status
        );
    }
}
