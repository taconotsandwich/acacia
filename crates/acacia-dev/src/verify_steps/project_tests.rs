fn project_test_fast_steps() -> Vec<Step> {
    let mut steps = [
        (
            "fast.test-framework-native-sdk",
            "project test native SDK",
            "acacia-test",
            Some("native"),
        ),
        (
            "fast.test-framework-derive",
            "project test static registration macros",
            "acacia-test-derive",
            None,
        ),
        (
            "fast.test-framework-host",
            "project test application host and evidence",
            "acacia-test-host",
            Some("player,input"),
        ),
        (
            "fast.test-framework-process",
            "project test process supervision contracts",
            "acacia-process-supervisor",
            None,
        ),
    ]
    .into_iter()
    .map(|(id, name, package, features)| {
        let mut args = vec!["test", "--locked", "-p", package, "--lib"];
        if let Some(features) = features {
            args.extend(["--features", features]);
        }
        libtest_step(
            id,
            name,
            args,
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(package, CargoTestTarget::Lib)],
        )
        .with_timeout(Duration::from_secs(1_200))
    })
    .collect::<Vec<_>>();
    steps.extend(project_test_doc_steps());
    steps.extend([
        nextest_step(
            "fast.test-framework-runner",
            "project test worker transport, selection, and report contracts",
            vec![
                "nextest",
                "run",
                "--locked",
                "-p",
                "acacia-test-runner",
                "--no-default-features",
                "--lib",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-test-runner",
                CargoTestTarget::Lib,
            )],
        )
        .with_timeout(Duration::from_secs(900)),
        nextest_step(
            "fast.test-framework-cli",
            "project test CLI selection, progress, and reports",
            vec![
                "nextest",
                "run",
                "--locked",
                "-p",
                "acacia-cli",
                "--no-default-features",
                "--features",
                "test",
                "--lib",
                "--bin",
                "acacia",
            ],
            LibtestSelection::new(None, false, false),
            vec![
                LibtestSuite::new("acacia-cli", CargoTestTarget::Lib).unix_only(),
                LibtestSuite::new("acacia-cli", CargoTestTarget::Bin("acacia")).unix_only(),
            ],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(1_200)),
        nextest_step(
            "fast.test-framework-cli-process",
            "project test CLI process cancellation and typed failure responses",
            vec![
                "nextest",
                "run",
                "--locked",
                "-p",
                "acacia-cli",
                "--no-default-features",
                "--features",
                "test",
                "--test",
                "project_test_process",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-cli",
                CargoTestTarget::IntegrationTest("project_test_process"),
            )
            .unix_only()],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(1_200)),
        project_runtime_test_step(
            "fast.test-framework-sessions",
            "project test App session lifecycle and input delivery",
            "full::testing::tests::session_tests",
        ),
        project_runtime_test_step(
            "fast.test-framework-ui",
            "project test semantic UI routing without a device",
            "full::testing::tests::ui_tests",
        ),
        project_runtime_test_step(
            "fast.test-framework-clocks",
            "project test independent frame and fixed clocks",
            "full::tests::clock",
        ),
        dotnet_testing_test_step(),
    ]);
    steps
}

fn project_test_doc_steps() -> Vec<Step> {
    [
        (
            "fast.test-framework-native-sdk-docs",
            "acacia-test",
            "acacia_test",
            Some("native"),
        ),
        (
            "fast.test-framework-derive-docs",
            "acacia-test-derive",
            "acacia_test_derive",
            None,
        ),
        (
            "fast.test-framework-host-docs",
            "acacia-test-host",
            "acacia_test_host",
            Some("player,input"),
        ),
        (
            "fast.test-framework-runner-docs",
            "acacia-test-runner",
            "acacia_test_runner",
            None,
        ),
    ]
    .into_iter()
    .map(|(id, package, crate_name, features)| {
        let mut args = vec!["test", "--locked", "-p", package, "--no-default-features", "--doc"];
        if let Some(features) = features {
            args.extend(["--features", features]);
        }
        libtest_step(
            id,
            "project test framework documentation tests",
            args,
            LibtestSelection::new(None, false, false),
            vec![doc_tests_suite(package, crate_name)],
        )
        .with_timeout(Duration::from_secs(1_200))
    })
    .collect()
}

pub(crate) fn project_test_steps() -> Vec<Step> {
    let mut steps = project_test_fast_steps();
    steps.extend([
        import_fixture_worker_step(),
        project_runtime_test_step(
            "editor.project-tests-enter-hooks",
            "project fixture preparation before gameplay entry",
            "full::tests::enter_hooks",
        ),
        project_runtime_test_step(
            "editor.project-tests-logs",
            "project test console evidence and startup diagnostics",
            "full::tests::logs",
        ),
        project_runtime_test_step(
            "editor.project-tests-authoring",
            "project test authoring sessions and production routes",
            "full::testing::editor::tests",
        )
        .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
        .requiring_workspace_executable(IMPORT_FIXTURE_WORKER),
        project_fixture_test_step(
            "editor.project-tests-native",
            "native project test isolation and gameplay conformance",
            "native_project",
            None,
        ),
        project_fixture_test_step(
            "player.project-tests-native",
            "native packed Player conformance",
            "player_project",
            Some("native_cases_execute_in_the_packaged_player_with_packed_assets"),
        ),
        project_fixture_test_step(
            "coreclr.project-tests-managed",
            "managed static discovery, gameplay conformance, and shipping exclusion",
            "managed_project",
            None,
        )
        .using_exclusive_resource(StepResource::DotnetOutput),
        project_fixture_test_step(
            "coreclr.project-tests-managed-editor",
            "managed authoring routes and rejected startup cleanup",
            "managed_editor_project",
            None,
        )
        .using_exclusive_resource(StepResource::DotnetOutput),
        project_fixture_test_step(
            "player.project-tests-coreclr",
            "managed packed CoreCLR Player conformance",
            "managed_player_project",
            Some("managed_cases_execute_in_the_packaged_player_with_packed_assets"),
        )
        .using_exclusive_resource(StepResource::DotnetOutput),
        project_fixture_test_step(
            "player.project-tests-nativeaot",
            "managed packed NativeAOT Player conformance",
            "managed_player_project",
            Some("managed_cases_execute_in_the_nativeaot_player_with_packed_assets"),
        )
        .using_exclusive_resource(StepResource::DotnetOutput),
        project_fixture_test_step(
            "web.project-tests-managed",
            "managed packed browser Player conformance",
            "managed_web_project",
            Some("managed_cases_execute_in_the_browser_player_with_packed_assets"),
        )
        .using_exclusive_resource(StepResource::DotnetOutput),
        project_fixture_test_step(
            "web.project-tests-managed-capture",
            "managed browser camera readback and retained PNG evidence",
            "managed_web_project",
            Some("managed_camera_frames_are_captured_in_the_browser_player"),
        )
        .using_exclusive_resource(StepResource::DotnetOutput)
        .using_exclusive_resource(StepResource::Gpu),
    ]);
    steps.extend(project_rendering_test_steps());
    steps
}

fn project_runtime_test_step(id: &'static str, name: &'static str, filter: &'static str) -> Step {
    libtest_step(
        id,
        name,
        vec![
            "test",
            "--locked",
            "-p",
            "acacia-editor-runtime",
            "--features",
            "project-tests,import-worker-fixtures",
            "--lib",
            filter,
            "--",
            "--test-threads=1",
        ],
        LibtestSelection::new(Some(filter), false, false),
        vec![LibtestSuite::new("acacia-editor-runtime", CargoTestTarget::Lib).unix_only()],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(1_800))
}

fn project_fixture_test_step(
    id: &'static str,
    name: &'static str,
    target: &'static str,
    filter: Option<&'static str>,
) -> Step {
    let mut args = vec![
        "test",
        "--locked",
        "-p",
        "acacia-test-runner",
        "--features",
        "build",
        "--test",
        target,
    ];
    if let Some(filter) = filter {
        args.push(filter);
    }
    args.extend(["--", "--ignored", "--test-threads=1"]);
    if filter.is_some() {
        args.push("--exact");
    }
    libtest_step(
        id,
        name,
        args,
        LibtestSelection::new(filter, filter.is_some(), true),
        vec![LibtestSuite::new(
            "acacia-test-runner",
            CargoTestTarget::IntegrationTest(target),
        )
        .unix_only()],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    // Each harness stages the fresh import worker beside its own executable.
    // Sharing this resource prevents another fixture from replacing that worker.
    .using_exclusive_resource(StepResource::ProjectPlayBuild)
    .with_env("CARGO_BUILD_JOBS", "3")
    .with_env("CARGO_INCREMENTAL", "0")
    .no_cache()
    // A fixture has several independently bounded builds: discovery, runtime
    // packaging, and subsequent snapshot comparison. Cold discovery alone was
    // measured above thirteen minutes; case frame/wall limits remain separate.
    .with_timeout(Duration::from_secs(7_200))
}

fn project_rendering_test_steps() -> Vec<Step> {
    vec![
        project_gpu_test_step(
            "gpu.project-tests-capture",
            "project test live renderer frame evidence",
            "acacia-editor-runtime",
            Some("project-tests,import-worker-fixtures"),
            "full::testing::tests::rendering_tests",
        ),
        project_gpu_test_step(
            "gpu.project-tests-editor-capture",
            "project test authoring mutation, undo, and scoped viewport capture",
            "acacia-editor-runtime",
            Some("project-tests,import-worker-fixtures"),
            "full::testing::editor_rendering_tests",
        )
        .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
        .requiring_workspace_executable(IMPORT_FIXTURE_WORKER),
        project_gpu_test_step(
            "gpu.project-tests-viewport-capture",
            "viewport capture freshness and failed readback rejection",
            "acacia-editor-host",
            None,
            "viewport::tests::capture",
        ),
    ]
}

fn project_gpu_test_step(
    id: &'static str,
    name: &'static str,
    package: &'static str,
    features: Option<&'static str>,
    filter: &'static str,
) -> Step {
    let mut args = vec!["test", "--locked", "-p", package, "--lib", filter];
    if let Some(features) = features {
        args.extend(["--features", features]);
    }
    required_libtest_step(
        id,
        name,
        args,
        RequiredCapabilityKind::GpuAdapter,
        LibtestSelection::new(Some(filter), false, false),
        vec![LibtestSuite::new(package, CargoTestTarget::Lib).unix_only()],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .using_exclusive_resource(StepResource::Gpu)
    .no_cache()
    .with_timeout(Duration::from_secs(1_800))
}
