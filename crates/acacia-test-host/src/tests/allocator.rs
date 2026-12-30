use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicU64, Ordering},
};

use acacia_test::{
    FailureKind, MeasureBudget, MeasureOptions, SourceLocation, TestCommand, TestDescriptor, TestFailure, TestLanguage,
    TestOptions, TestStatus, engine::AllocationSnapshot,
};

use crate::{CaptureFuture, Host, HostError, MeasurementProbes, TestSession, evidence::Evidence};

use super::CountingAllocator;

#[global_allocator]
static TEST_ALLOCATOR: CountingAllocator = CountingAllocator;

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
    assert!(CountingAllocator::is_installed());
    let directory = tempfile::tempdir().unwrap();
    let evidence = Evidence::new(directory.path().join("run"), directory.path(), "perf", false).unwrap();
    let mut fake_ms = VecDeque::from([12.0, 4.0, 8.0, 6.0]);
    let rss_reads = Arc::new(AtomicU32::new(0));
    let rss_counter = Arc::clone(&rss_reads);
    let synthetic_allocs = Arc::new((AtomicU64::new(0), AtomicU64::new(0)));
    let alloc_reader = Arc::clone(&synthetic_allocs);
    let probes = MeasurementProbes::new(
        move |_| fake_ms.pop_front().expect("fake frame duration"),
        move || AllocationSnapshot {
            allocations: alloc_reader.0.load(Ordering::Relaxed),
            deallocations: 0,
            allocated_bytes: alloc_reader.1.load(Ordering::Relaxed),
            deallocated_bytes: 0,
            peak_live_bytes: 0,
        },
        move || {
            rss_counter.fetch_add(1, Ordering::Relaxed);
            33_554_432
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
                max_peak_rss_bytes: Some(64 * 1024 * 1024),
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
    assert_eq!(rss_reads.load(Ordering::Relaxed), 1, "RSS read once per window");
    assert_eq!(result.measurements.len(), 1);
    let measurement = &result.measurements[0];
    assert_eq!(measurement.name, "combat.frame");
    assert_eq!(measurement.sample_frames, 4);
    assert_eq!(measurement.min_frame_ms, 4.0);
    assert_eq!(measurement.median_frame_ms, 7.0);
    assert_eq!(measurement.p95_frame_ms, 12.0);
    assert_eq!(measurement.max_frame_ms, 12.0);
    assert_eq!(measurement.allocations_per_frame, 1);
    assert_eq!(measurement.allocated_bytes_per_frame, 1024);
    assert_eq!(measurement.peak_rss_bytes, 33_554_432);
    assert_eq!(measurement.managed_allocated_bytes_per_frame, Some(512));
}

#[test]
fn budget_violation_records_measurement_and_names_measured_limit_and_frames() {
    let directory = tempfile::tempdir().unwrap();
    let evidence = Evidence::new(directory.path().join("run"), directory.path(), "budget", false).unwrap();
    let mut fake_ms = VecDeque::from([20.0, 22.0, 24.0]);
    let probes = MeasurementProbes::new(
        move |_| fake_ms.pop_front().expect("fake frame duration"),
        AllocationSnapshot::default,
        || 16_777_216,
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
    assert!(CountingAllocator::is_installed());
    let before = acacia_test::engine::snapshot_allocations();
    let probe_block = vec![0xCDu8; 4096];
    std::hint::black_box(&probe_block);
    let during = acacia_test::engine::snapshot_allocations();
    assert!(during.allocations > before.allocations);
    assert!(during.allocated_bytes >= before.allocated_bytes + 4096);
    drop(probe_block);
    let after = acacia_test::engine::snapshot_allocations();
    assert!(after.deallocations > during.deallocations);
    assert!(after.deallocated_bytes >= during.deallocated_bytes + 4096);

    let directory = tempfile::tempdir().unwrap();
    let evidence = Evidence::new(directory.path().join("run"), directory.path(), "alloc", false).unwrap();
    let mut fake_ms = VecDeque::from([1.0, 1.0, 1.0]);
    let probes = MeasurementProbes::new(
        move |_| fake_ms.pop_front().expect("fake frame duration"),
        acacia_test::engine::snapshot_allocations,
        || 8_388_608,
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
}

#[test]
fn shipped_player_and_editor_do_not_link_the_counting_allocator() {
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
            !source.contains("CountingAllocator") && !source.contains("global_allocator"),
            "{entry} must not install the counting allocator"
        );
    }
}
