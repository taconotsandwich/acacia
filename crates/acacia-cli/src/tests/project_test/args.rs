use super::*;
use clap::Parser;
use std::path::Path;

#[derive(Parser)]
struct TestCli {
    #[command(subcommand)]
    action: TestAction,
}

#[test]
fn microphone_grant_requires_an_explicit_device() {
    assert!(TestCli::try_parse_from(["acacia-test", "run", "--grant-microphone"]).is_err());
    let cli = TestCli::try_parse_from([
        "acacia-test",
        "run",
        "--target",
        "ios-simulator",
        "--device",
        "owned",
        "--grant-microphone",
    ])
    .unwrap();
    let TestAction::Run(args) = cli.action else { panic!() };
    assert!(args.grant_microphone);
    assert_eq!(args.device.as_deref(), Some("owned"));
}

#[test]
fn selection_and_report_options_parse_into_the_shared_runner_request() {
    let cli = TestCli::try_parse_from([
        "acacia-test",
        "run",
        "--project",
        "game",
        "--filter",
        "movement",
        "--tag",
        "smoke",
        "--tag",
        "input",
        "--id",
        "walk",
        "--id",
        "run",
        "--host",
        "player",
        "--target",
        "web",
        "--presentation",
        "offscreen",
        "--gpu-adapter",
        "software",
        "--format",
        "jsonl",
        "--contracts",
        "contracts.json",
        "--coverage-report",
        "ci/coverage.json",
        "--json-report",
        "ci/results.json",
        "--junit-report",
        "ci/results.xml",
        "--update-baselines",
    ])
    .unwrap();
    let TestAction::Run(args) = cli.action else { panic!() };
    assert_eq!(args.host, Some(acacia_test::TestHost::Player));
    assert_eq!(args.target, acacia_test_runner::TestTarget::Web);
    assert_eq!(args.presentation, Some(acacia_test::TestPresentation::Offscreen));
    assert_eq!(args.format, OutputFormat::Jsonl);
    assert_eq!(args.gpu_adapter, Some(acacia_test::TestGpuAdapter::Software));
    assert_eq!(args.json_report, Some("ci/results.json".into()));
    assert_eq!(args.junit_report, Some("ci/results.xml".into()));
    assert_eq!(args.coverage_report, Some("ci/coverage.json".into()));
    assert!(args.update_baselines);
    let arguments: TestArguments = serde_json::from_value(serde_json::to_value(args.arguments()).unwrap()).unwrap();
    assert_eq!(arguments.format, Some(OutputFormat::Jsonl));
    assert_eq!(
        arguments.managed_runtime,
        Some(acacia_test_runner::TestRuntime::Default)
    );
    assert_eq!(arguments.coverage_report, Some("ci/coverage.json".into()));
    let request = arguments.request(&args.selection.project);
    assert_eq!(request.project, std::path::PathBuf::from("game"));
    assert_eq!(request.host, Some(acacia_test::TestHost::Player));
    assert_eq!(request.target, acacia_test_runner::TestTarget::Web);
    assert!(request.update_baselines);
    assert_eq!(request.suite, acacia_test_runner::TestSuite::All);
    assert_eq!(request.filter.as_deref(), Some("movement"));
    assert_eq!(request.tags, ["smoke", "input"]);
    assert_eq!(request.ids, ["walk", "run"]);
}

#[test]
fn suite_selector_parses_cargo_engine_and_rejects_unknown_values() {
    for action in ["list", "run"] {
        let omitted = TestCli::try_parse_from(["acacia-test", action]).unwrap();
        let omitted_suite = match omitted.action {
            TestAction::List(args) => args.arguments().request(Path::new(".")).suite,
            TestAction::Run(args) => args.arguments().request(Path::new(".")).suite,
            TestAction::Build(_) => unreachable!(),
        };
        assert_eq!(omitted_suite, acacia_test_runner::TestSuite::All);

        for (raw, expected) in [
            ("cargo", acacia_test_runner::TestSuite::Cargo),
            ("engine", acacia_test_runner::TestSuite::Engine),
        ] {
            let parsed = TestCli::try_parse_from(["acacia-test", action, "--suite", raw]).unwrap();
            let suite = match parsed.action {
                TestAction::List(args) => args.arguments().request(Path::new(".")).suite,
                TestAction::Run(args) => args.arguments().request(Path::new(".")).suite,
                TestAction::Build(_) => unreachable!(),
            };
            assert_eq!(suite, expected);
        }

        assert!(TestCli::try_parse_from(["acacia-test", action, "--suite", "doctest"]).is_err());
    }
}

#[test]
fn image_budgets_parse_for_list_run_and_the_editor_build_command() {
    for action in ["list", "run"] {
        let budget = |arguments: &[&str]| {
            let cli =
                TestCli::try_parse_from(["acacia-test", action].into_iter().chain(arguments.iter().copied())).unwrap();
            match cli.action {
                TestAction::List(args) => args.arguments().build_timeout_secs,
                TestAction::Run(args) => args.arguments().build_timeout_secs,
                TestAction::Build(_) => unreachable!(),
            }
        };
        assert_eq!(budget(&[]), Some(acacia_test_runner::DEFAULT_BUILD_TIMEOUT.as_secs()));
        assert_eq!(budget(&["--build-timeout-secs", "3600"]), Some(3600));
        assert!(TestCli::try_parse_from(["acacia-test", action, "--build-timeout-secs", "0",]).is_err());
    }
    let editor = TestCli::try_parse_from(["acacia-test", "build", "--build-timeout-ms", "1234567"]).unwrap();
    let TestAction::Build(args) = editor.action else {
        panic!()
    };
    assert_eq!(args.build_timeout_ms, 1234567);
}

#[test]
fn malformed_modes_and_unpaired_coverage_options_fail_before_execution() {
    for (option, value) in [
        ("--host", "mobile"),
        ("--presentation", "hidden"),
        ("--gpu-adapter", "automatic"),
        ("--format", "xml"),
        ("--target", "ios-device"),
        ("--managed-runtime", "mono"),
        ("--coverage-report", "coverage.json"),
    ] {
        assert!(TestCli::try_parse_from(["acacia-test", "run", option, value]).is_err());
    }
    let cli = TestCli::try_parse_from(["acacia-test", "run"]).unwrap();
    let TestAction::Run(args) = cli.action else { panic!() };
    assert!(!args.update_baselines);
    assert_eq!(args.format, OutputFormat::Human);
}

#[test]
fn the_flags_become_arguments_the_route_specs_accept() {
    use acacia_editor_protocol::{
        agentic,
        routes::{api, route_spec, validate_argument_types},
    };
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
    let selection = [
        "--suite",
        "engine",
        "--filter",
        "walk",
        "--tag",
        "smoke",
        "--id",
        "walk",
        "--build-timeout-secs",
        "60",
        "--format",
        "jsonl",
    ];
    let list = TestCli::try_parse_from(["acacia-test", "list"].into_iter().chain(selection)).unwrap();
    let run = TestCli::try_parse_from(["acacia-test", "run"].into_iter().chain(selection).chain([
        "--host",
        "player",
        "--target",
        "ios-simulator",
        "--managed-runtime",
        "nativeaot",
        "--device",
        "owned",
        "--grant-microphone",
        "--presentation",
        "windowed",
        "--gpu-adapter",
        "hardware",
        "--artifact-root",
        "out",
        "--contracts",
        "contracts.json",
        "--coverage-report",
        "coverage.json",
        "--json-report",
        "r.json",
        "--junit-report",
        "r.xml",
        "--update-baselines",
    ]))
    .unwrap();
    let (TestAction::List(list), TestAction::Run(run)) = (list.action, run.action) else {
        panic!()
    };
    for (route, arguments) in [
        (api::PROJECT_TEST_LIST, list.arguments()),
        (api::PROJECT_TEST_RUN, run.arguments()),
    ] {
        let value = serde_json::to_value(arguments).unwrap();
        let request = agentic::request(route, value).unwrap();
        validate_argument_types(route_spec(route).unwrap(), &request.arguments).unwrap();
    }
}
