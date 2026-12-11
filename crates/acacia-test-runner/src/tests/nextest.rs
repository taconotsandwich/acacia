use std::path::Path;

use acacia_test::{FailureKind, TestHost, TestLanguage};

use crate::nextest::{
    CargoCaseOutcome, NextestRunEvent, NextestToolError, build_exact_filter_expression, format_cargo_test_id,
    is_cargo_test_id, parse_cargo_test_id, protocol, tool,
};
use crate::{TestRunRequest, TestRunner, TestSuite, TestTarget};

#[test]
fn stable_cargo_test_ids_roundtrip_manifest_binary_and_case() {
    let id = format_cargo_test_id(
        "assets\\scripts\\rust\\game\\Cargo.toml",
        "game::integration",
        "movement::tests::jumps_high",
    );
    assert_eq!(
        id,
        "cargo:assets/scripts/rust/game/Cargo.toml#game::integration#movement::tests::jumps_high"
    );
    assert!(is_cargo_test_id(&id));
    assert_eq!(
        parse_cargo_test_id(&id),
        Some((
            "assets/scripts/rust/game/Cargo.toml",
            "game::integration",
            "movement::tests::jumps_high"
        ))
    );
    assert!(!is_cargo_test_id("movement::jump"));
    assert!(!is_cargo_test_id("cargo:only-manifest#binary"));
    assert!(!is_cargo_test_id("cargo:#binary#case"));
}

#[test]
fn nextest_list_json_parser_filters_ignored_and_skipped_suites() {
    let payload = serde_json::json!({
        "test-count": 3,
        "rust-suites": {
            "game": {
                "package-name": "game",
                "binary-id": "game",
                "binary-name": "game",
                "status": "listed",
                "testcases": {
                    "z_pass": { "ignored": false, "filter-match": { "status": "matches" } },
                    "a_pass": { "ignored": false, "filter-match": { "status": "matches" } },
                    "skip_me": { "ignored": true, "filter-match": { "status": "mismatch" } }
                }
            },
            "game::skipped": {
                "package-name": "game",
                "binary-id": "game::skipped",
                "binary-name": "skipped",
                "status": "skipped",
                "testcases": {
                    "should_not_appear": { "ignored": false, "filter-match": { "status": "matches" } }
                }
            }
        }
    });
    let cases = protocol::parse_nextest_list_json(
        payload.to_string().as_bytes(),
        "scripts/game/Cargo.toml",
        Path::new("/proj/scripts/game/Cargo.toml"),
        Path::new("/proj"),
        true,
        &[],
    )
    .unwrap();
    let ids: Vec<&str> = cases.iter().map(|case| case.descriptor.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "cargo:scripts/game/Cargo.toml#game#a_pass",
            "cargo:scripts/game/Cargo.toml#game#z_pass"
        ]
    );
    assert_eq!(cases[0].libtest_name(), "game::game$a_pass");
    assert_eq!(cases[0].descriptor.language, TestLanguage::Rust);
    assert_eq!(cases[0].descriptor.source.file, "scripts/game/Cargo.toml");
}

#[test]
fn exact_filter_expression_escapes_and_joins_binary_and_case() {
    let expr = build_exact_filter_expression(&[("game", "math::adds"), ("game::bin/tool", "cli::runs (fast)")]);
    assert_eq!(
        expr,
        "(binary_id(=game) & test(=math::adds)) | (binary_id(=game::bin\\/tool) & test(=cli::runs\\ \\(fast\\)))"
    );
}

#[test]
fn libtest_json_plus_stream_parser_reads_started_ok_failed_and_timeout() {
    let stream = concat!(
        "{\"type\":\"suite\",\"event\":\"started\",\"test_count\":2}\n",
        "{\"type\":\"test\",\"event\":\"started\",\"name\":\"game::game$ok_case\"}\n",
        "{\"type\":\"test\",\"event\":\"ok\",\"name\":\"game::game$ok_case\",\"exec_time\":0.042}\n",
        "{\"type\":\"test\",\"event\":\"failed\",\"name\":\"game::game$bad_case\",",
        "\"exec_time\":0.15,\"stdout\":\"panicked at math\"}\n",
        "{\"type\":\"test\",\"event\":\"timeout\",\"name\":\"game::game$slow_case\",\"exec_time\":30.0}\n",
    );
    let events = protocol::parse_libtest_json_stream(stream.as_bytes()).unwrap();
    assert_eq!(
        events,
        vec![
            NextestRunEvent::TestStarted {
                name: "game::game$ok_case".to_string()
            },
            NextestRunEvent::TestFinished {
                name: "game::game$ok_case".to_string(),
                outcome: CargoCaseOutcome::Passed,
                elapsed_ms: 42,
                stdout: None,
            },
            NextestRunEvent::TestFinished {
                name: "game::game$bad_case".to_string(),
                outcome: CargoCaseOutcome::Failed,
                elapsed_ms: 150,
                stdout: Some("panicked at math".to_string()),
            },
            NextestRunEvent::TestFinished {
                name: "game::game$slow_case".to_string(),
                outcome: CargoCaseOutcome::TimedOut,
                elapsed_ms: 30_000,
                stdout: None,
            },
        ]
    );
}

#[test]
fn pinned_nextest_version_matches_repo_config() {
    assert_eq!(tool::pinned_version(), "0.9.151");
    assert_eq!(
        tool::parse_nextest_version("cargo-nextest 0.9.151 (6b3f99457 2026-11-02)\nrelease: 0.9.151\n"),
        Some("0.9.151")
    );
}

#[cfg(unix)]
#[test]
fn pinned_nextest_resolver_enforces_exact_version_and_reports_missing() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let good = temp.path().join("good-nextest");
    std::fs::write(&good, "#!/bin/sh\necho 'cargo-nextest 0.9.151 (abc)'\n").unwrap();
    std::fs::set_permissions(&good, std::fs::Permissions::from_mode(0o755)).unwrap();

    let wrong = temp.path().join("wrong-nextest");
    std::fs::write(&wrong, "#!/bin/sh\necho 'cargo-nextest 0.9.99 (old)'\n").unwrap();
    std::fs::set_permissions(&wrong, std::fs::Permissions::from_mode(0o755)).unwrap();

    let resolved = tool::resolve_with(Some(&good), None, None, None, None, None, "0.9.151").unwrap();
    assert_eq!(resolved.version(), "0.9.151");

    let env_resolved = tool::resolve_with(
        None,
        Some(good.as_os_str().to_os_string()),
        None,
        None,
        None,
        None,
        "0.9.151",
    )
    .unwrap();
    assert_eq!(env_resolved.version(), "0.9.151");

    let wrong_err = tool::resolve_with(Some(&wrong), None, None, None, None, None, "0.9.151").unwrap_err();
    assert!(matches!(wrong_err, NextestToolError::Misconfigured(ref msg) if msg.contains("0.9.99")));

    let missing_err = tool::resolve_with(None, None, None, None, None, None, "0.9.151").unwrap_err();
    assert!(matches!(missing_err, NextestToolError::NotInstalled { .. }));
    assert!(missing_err.to_string().contains(tool::NEXTEST_PATH_ENV));
}

#[test]
fn cargo_suite_rejects_engine_host_target_and_runtime_overrides() {
    let project = tempfile::tempdir().unwrap();
    let runner = TestRunner::with_builder(|_, _, _| panic!("invalid cargo request must never build"));

    let mut web_req = TestRunRequest::new(project.path());
    web_req.suite = TestSuite::Cargo;
    web_req.target = TestTarget::Web;
    let err = runner.run(&web_req, |_| {}).unwrap_err();
    assert_eq!(err.kind, FailureKind::Capability);

    let mut host_req = TestRunRequest::new(project.path());
    host_req.suite = TestSuite::Cargo;
    host_req.host = Some(TestHost::Player);
    let err = runner.run(&host_req, |_| {}).unwrap_err();
    assert_eq!(err.kind, FailureKind::Capability);
}

#[cfg(all(unix, feature = "build"))]
mod real_nextest {
    use std::path::PathBuf;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    use acacia_test::{TestEvent, TestStatus};

    use crate::write_junit;

    use super::*;

    fn create_cargo_script_project() -> tempfile::TempDir {
        let project = tempfile::tempdir().unwrap();
        let crate_dir = project.path().join("scripts/game_logic");
        std::fs::create_dir_all(crate_dir.join("src")).unwrap();
        std::fs::create_dir_all(crate_dir.join("tests")).unwrap();
        std::fs::write(
            project.path().join("acacia.toml"),
            r#"[project]
name = "cargo-test-game"
version = "0.1.0"

[engine.packages]
enabled = []

[native_plugins]
game_logic = { path = "scripts/game_logic", importers = false }
"#,
        )
        .unwrap();
        std::fs::write(
            project.path().join("Cargo.toml"),
            r#"[workspace]
members = ["scripts/game_logic"]
resolver = "2"
"#,
        )
        .unwrap();
        std::fs::write(
            crate_dir.join("Cargo.toml"),
            r#"[package]
name = "game_logic"
version = "0.1.0"
edition = "2024"
"#,
        )
        .unwrap();
        std::fs::write(
            crate_dir.join("src/lib.rs"),
            r#"/// Doctests stay out of `acacia test`.
///
/// ```
/// assert_eq!(game_logic::score(2, 3), 5);
/// ```
pub fn score(a: i32, b: i32) -> i32 {
    a + b
}

#[cfg(test)]
mod tests {
    #[test]
    fn unit_passes() {
        assert_eq!(super::score(2, 2), 4);
    }

    #[test]
    fn unit_fails() {
        assert_eq!(super::score(2, 2), 5, "expected score mismatch");
    }

    #[test]
    #[ignore]
    fn ignored_case() {
        panic!("ignored tests must stay excluded");
    }
}
"#,
        )
        .unwrap();
        std::fs::write(
            crate_dir.join("tests/rules.rs"),
            r#"#[test]
fn integration_passes() {
    assert_eq!(game_logic::score(10, 5), 15);
}
"#,
        )
        .unwrap();
        project
    }

    fn resolve_host_pinned_nextest() -> PathBuf {
        tool::resolve(None)
            .expect("pinned cargo-nextest 0.9.151 must be available for Cargo script test suite")
            .executable()
            .to_path_buf()
    }

    #[test]
    fn cargo_only_list_and_exact_id_run_never_build_engine_image_and_exclude_doctests() {
        let project = create_cargo_script_project();
        let nextest = resolve_host_pinned_nextest();
        let engine_builds = Arc::new(AtomicUsize::new(0));
        let builds_clone = Arc::clone(&engine_builds);
        let runner = TestRunner::with_builder(move |_, _, _| {
            builds_clone.fetch_add(1, Ordering::SeqCst);
            panic!("cargo-only list or run must never build an engine image");
        })
        .with_nextest_path(&nextest);

        let listed = runner
            .discover_suite(project.path(), TestSuite::Cargo, Arc::new(AtomicBool::new(false)))
            .unwrap();
        let ids: Vec<&str> = listed.iter().map(|test| test.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "cargo:scripts/game_logic/Cargo.toml#game_logic#tests::unit_fails",
                "cargo:scripts/game_logic/Cargo.toml#game_logic#tests::unit_passes",
                "cargo:scripts/game_logic/Cargo.toml#game_logic::rules#integration_passes",
            ]
        );
        assert_eq!(engine_builds.load(Ordering::SeqCst), 0);

        // Exact-id run of one passing case runs only that case and writes JSON + JUnit reports.
        let mut exact_req = TestRunRequest::new(project.path());
        exact_req.suite = TestSuite::Cargo;
        exact_req.ids = vec!["cargo:scripts/game_logic/Cargo.toml#game_logic::rules#integration_passes".to_string()];
        let mut events = Vec::new();
        let report = runner.run(&exact_req, |event| events.push(event)).unwrap();
        assert_eq!(engine_builds.load(Ordering::SeqCst), 0);
        assert!(report.passed());
        assert_eq!(report.discovered, 3);
        assert_eq!(report.results.len(), 1);
        assert_eq!(
            report.results[0].descriptor.id,
            "cargo:scripts/game_logic/Cargo.toml#game_logic::rules#integration_passes"
        );
        assert!(report.artifact_root.join("results.json").is_file());
        assert!(events.iter().any(|event| matches!(event, TestEvent::Started { .. })));
        assert!(events.iter().any(|event| matches!(event, TestEvent::Finished { .. })));

        // Running both a passing and failing case reports both (--no-fail-fast, --retries 0)
        // and captures panic output in failure details and JUnit XML.
        let mut mixed_req = TestRunRequest::new(project.path());
        mixed_req.suite = TestSuite::Cargo;
        mixed_req.ids = vec![
            "cargo:scripts/game_logic/Cargo.toml#game_logic#tests::unit_passes".to_string(),
            "cargo:scripts/game_logic/Cargo.toml#game_logic#tests::unit_fails".to_string(),
        ];
        let mixed = runner.run(&mixed_req, |_| {}).unwrap();
        assert!(!mixed.passed());
        assert_eq!(mixed.results.len(), 2);
        let failed = mixed
            .results
            .iter()
            .find(|result| result.descriptor.id.ends_with("tests::unit_fails"))
            .unwrap();
        assert_eq!(failed.status, TestStatus::Failed);
        assert!(
            failed.failures[0].message.contains("expected score mismatch"),
            "{:?}",
            failed.failures
        );
        assert!(failed.artifacts.iter().any(|artifact| artifact == "output.txt"));

        let junit_path = project.path().join("junit.xml");
        write_junit(&mixed, &junit_path).unwrap();
        let xml = std::fs::read_to_string(&junit_path).unwrap();
        assert!(xml.contains("cargo:scripts/game_logic/Cargo.toml#game_logic#tests::unit_passes"));
        assert!(xml.contains("cargo:scripts/game_logic/Cargo.toml#game_logic#tests::unit_fails"));
        assert!(xml.contains("expected score mismatch"));
        assert_eq!(engine_builds.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn default_all_suite_merges_engine_and_cargo_cases_into_one_report() {
        use acacia_test::{TestProgress, TestResult, TestSessionResponse, WorkerResponse, WorkerResponseEnvelope};

        let project = create_cargo_script_project();
        let nextest = resolve_host_pinned_nextest();
        let engine_case = crate::tests::descriptor();
        let frame = |id, response| {
            let json = serde_json::to_string(&WorkerResponseEnvelope { id: Some(id), response }).unwrap();
            format!(
                "printf '%s\\n' '{}'\n",
                json.replace(char::from(39), &format!("'{}''", char::from(92)))
            )
        };
        let discovered = frame(
            1,
            WorkerResponse::Session(Ok(TestSessionResponse::Discovered {
                tests: vec![engine_case.clone()],
            })),
        );
        let progress = frame(
            1,
            WorkerResponse::Session(Ok(TestSessionResponse::Progress {
                state: TestProgress {
                    status: TestStatus::Passed,
                    frames: 1,
                    fixed_ticks: 1,
                    failures: Vec::new(),
                    commands: Vec::new(),
                    logs: Vec::new(),
                },
            })),
        );
        let finished = frame(
            2,
            WorkerResponse::Session(Ok(TestSessionResponse::Finished {
                result: Box::new(TestResult {
                    descriptor: engine_case.clone(),
                    status: TestStatus::Passed,
                    frames: 1,
                    fixed_ticks: 1,
                    elapsed_ms: 5,
                    failures: Vec::new(),
                    observations: Vec::new(),
                    artifacts: Vec::new(),
                    logs: Vec::new(),
                }),
            })),
        );
        let stopped_discover = frame(2, WorkerResponse::Stopped(Ok(())));
        let stopped_run = frame(3, WorkerResponse::Stopped(Ok(())));
        let script = format!(
            "#!/bin/sh\nIFS= read -r first || exit 0\ncase \"$first\" in\n  \
             *discover*) {discovered} IFS= read -r _ || exit 0; {stopped_discover} ;;\n  \
             *) {progress} IFS= read -r _ || exit 0; {finished} IFS= read -r _ || exit 0; {stopped_run} ;;\nesac\n"
        );
        let worker = project.path().join("fake-worker");
        acacia_fs::test_support::write_executable(&worker, &script);
        let runner = TestRunner::with_builder(move |_, _, _| Ok(crate::TestImage::native(worker.clone())))
            .with_nextest_path(&nextest);

        let listed = runner
            .discover(project.path(), Arc::new(AtomicBool::new(false)))
            .unwrap();
        assert_eq!(listed.len(), 4);
        assert!(listed.iter().any(|case| case.id == engine_case.id));
        assert!(listed.iter().any(|case| case.id.ends_with("integration_passes")));

        let mut request = TestRunRequest::new(project.path());
        request.ids = vec![
            engine_case.id.clone(),
            "cargo:scripts/game_logic/Cargo.toml#game_logic::rules#integration_passes".to_string(),
        ];
        let report = runner.run(&request, |_| {}).unwrap();
        assert!(report.passed());
        assert_eq!(report.discovered, 4);
        assert_eq!(report.results.len(), 2);
        assert_eq!(report.results[0].descriptor.id, engine_case.id);
        assert_eq!(
            report.results[1].descriptor.id,
            "cargo:scripts/game_logic/Cargo.toml#game_logic::rules#integration_passes"
        );
    }

    #[test]
    fn engine_only_suite_skips_cargo_discovery_even_when_nextest_is_missing() {
        let project = create_cargo_script_project();
        let missing_nextest = project.path().join("nonexistent-nextest");
        let engine_builds = Arc::new(AtomicUsize::new(0));
        let builds_clone = Arc::clone(&engine_builds);
        let runner = TestRunner::with_builder(move |_, _, _| {
            builds_clone.fetch_add(1, Ordering::SeqCst);
            Err(acacia_test::TestFailure::new(
                FailureKind::Setup,
                "engine build reached",
            ))
        })
        .with_nextest_path(missing_nextest);

        let err = runner
            .discover_suite(project.path(), TestSuite::Engine, Arc::new(AtomicBool::new(false)))
            .unwrap_err();
        assert!(err.message.contains("engine build reached"), "{err}");
        assert_eq!(engine_builds.load(Ordering::SeqCst), 1);
    }
}
