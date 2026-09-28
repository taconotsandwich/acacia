pub(crate) fn coreclr_steps() -> Vec<Step> {
    let mut steps = coreclr_fixture_steps();
    steps.extend(coreclr_no_run_steps());
    steps.extend([
        isolated_coreclr_step(
            "coreclr.scripted-play",
            "CoreCLR scripted play",
            "scripted_play",
            "coreclr_script_executes_and_mutates_transform",
        ),
        libtest_step(
            "coreclr.mixed-scripted-play",
            "CoreCLR and linked Rust scripts in one project child",
            vec![
                "test",
                "-p",
                "acacia-play-child",
                "--test",
                "project_play",
                "managed_and_native_scripts_run_in_one_session",
                "--",
                "--ignored",
                "--exact",
                "--test-threads=1",
            ],
            LibtestSelection::new(
                Some("managed_and_native_scripts_run_in_one_session"),
                true,
                true,
            ),
            vec![LibtestSuite::new(
                "acacia-play-child",
                CargoTestTarget::IntegrationTest("project_play"),
            )],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .using_exclusive_resource(StepResource::CoreClr)
        .using_exclusive_resource(StepResource::DotnetOutput)
        .using_exclusive_resource(StepResource::ProjectPlayBuild)
        .no_cache()
        .with_timeout(Duration::from_secs(3600)),
        isolated_coreclr_step(
            "coreclr.input-injection",
            "CoreCLR input injection",
            "input_injection",
            "injected_keys_reach_a_script_via_the_keyboard_api",
        ),
        libtest_step(
            "coreclr.hot-reload-state",
            "CoreCLR reload preserves native field state",
            vec![
                "test",
                "-p",
                "acacia-script-cs",
                "--features",
                "dotnet,dimension-3d",
                "--test",
                "script_lifecycle",
                "hot_reload_preserves_state_and_applies_new_speed",
                "--",
                "--exact",
            ],
            LibtestSelection::new(
                Some("hot_reload_preserves_state_and_applies_new_speed"),
                true,
                false,
            ),
            vec![LibtestSuite::new(
                "acacia-script-cs",
                CargoTestTarget::IntegrationTest("script_lifecycle"),
            )],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .using_exclusive_resource(StepResource::CoreClr)
        .using_exclusive_resource(StepResource::DotnetOutput)
        .with_timeout(Duration::from_secs(600)),
        // The fixture build this test drives inherits stdout, so libtest must
        // keep its parallel printer: `--test-threads=1` writes the `test ... `
        // prefix before the run and `dotnet build` lands inside that line.
        libtest_step(
            "coreclr.managed-abi-handshake",
            "CoreCLR managed ABI handshake",
            vec![
                "test",
                "-p",
                "acacia-script-cs",
                "--features",
                "dotnet",
                "--test",
                "script_lifecycle",
                "built_editor_engine_reports_the_editor_managed_abi_handshake",
                "--",
                "--exact",
            ],
            LibtestSelection::new(
                Some("built_editor_engine_reports_the_editor_managed_abi_handshake"),
                true,
                false,
            ),
            vec![LibtestSuite::new(
                "acacia-script-cs",
                CargoTestTarget::IntegrationTest("script_lifecycle"),
            )],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .using_exclusive_resource(StepResource::CoreClr)
        .using_exclusive_resource(StepResource::DotnetOutput)
        .with_timeout(Duration::from_secs(600)),
    ]);
    steps
}

fn coreclr_fixture_steps() -> Vec<Step> {
    vec![
        import_fixture_worker_step(),
        // The staged destination is whatever directory Cargo puts the libtest
        // hosts in, so no artifact declaration can cover it and no cache entry
        // can prove it still exists.
        Step::command(
            "coreclr.fixture-import-worker",
            "CoreCLR sibling import worker fixture",
            "cargo",
            vec![
                "run",
                "-p",
                "acacia-dev",
                "--",
                "coreclr-import-fixture",
                IMPORT_FIXTURE_WORKER,
            ],
        )
        .with_artifact_evidence()
        .requiring_host(HostPlatform::UnixDesktop)
        .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
        .using_exclusive_resource(StepResource::CoreClr)
        .using_exclusive_resource(StepResource::DotnetOutput)
        .no_cache()
        .with_timeout(Duration::from_secs(1_200)),
    ]
}

pub(crate) fn coreclr_no_run_steps() -> Vec<Step> {
    vec![
        coreclr_no_run_step(
            "coreclr.scripted-play-compile",
            "CoreCLR scripted play compile",
            "scripted_play",
        ),
        coreclr_no_run_step(
            "coreclr.input-injection-compile",
            "CoreCLR input injection compile",
            "input_injection",
        ),
    ]
}

pub(crate) fn coreclr_no_run_step(
    id: &'static str,
    name: &'static str,
    test_file: &'static str,
) -> Step {
    Step::command(
        id,
        name,
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            test_file,
            "--no-run",
        ],
    )
    .with_evidence(EvidencePolicy::CompileOnly)
    .requiring_host(HostPlatform::UnixDesktop)
    .using_exclusive_resource(StepResource::CoreClr)
    .using_exclusive_resource(StepResource::DotnetOutput)
    .with_timeout(Duration::from_secs(180))
}

pub(crate) fn isolated_coreclr_step(
    id: &'static str,
    name: &'static str,
    test_file: &'static str,
    test_name: &'static str,
) -> Step {
    libtest_step(
        id,
        name,
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            test_file,
            test_name,
            "--",
            "--ignored",
            "--exact",
            "--test-threads=1",
        ],
        LibtestSelection::new(Some(test_name), true, true),
        vec![LibtestSuite::new(
            "acacia-editor-runtime",
            CargoTestTarget::IntegrationTest(test_file),
        )],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_env("RUST_TEST_THREADS", "1")
    .with_env("ACACIA_VERIFY_STRICT_CORECLR", "1")
    .using_exclusive_resource(StepResource::CoreClr)
    .using_exclusive_resource(StepResource::DotnetOutput)
    .with_timeout(Duration::from_secs(300))
}
