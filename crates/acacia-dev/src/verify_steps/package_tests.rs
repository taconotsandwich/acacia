fn dev_test_step() -> Step {
    libtest_step(
        "fast.dev-tests",
        "dev runner unit tests",
        vec!["test", "-p", "acacia-dev"],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            dev_bin_suite(),
            backend_conformance_suite(),
            LibtestSuite::new(
                "acacia-dev",
                CargoTestTarget::IntegrationTest("net_impairment"),
            ),
            LibtestSuite::new(
                "acacia-dev",
                CargoTestTarget::IntegrationTest("dependency_contract"),
            ),
            LibtestSuite::new(
                "acacia-dev",
                CargoTestTarget::IntegrationTest("command_help"),
            ),
            LibtestSuite::for_hosts(
                "acacia-dev",
                CargoTestTarget::IntegrationTest("mutants"),
                HostExpectations::unix((), ()),
            ),
            LibtestSuite::for_hosts(
                "acacia-dev",
                CargoTestTarget::IntegrationTest("run_steps"),
                HostExpectations::unix((), ()),
            ),
        ],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_env("RUST_TEST_THREADS", "1")
    // Concurrent steps share one target directory, so a step's wall time
    // includes queueing on cargo's artifact-directory lock behind its
    // neighbours. The budget covers that queue, not the tests.
    .with_timeout(Duration::from_secs(1_200))
}

fn dev_bin_suite() -> LibtestSuite {
    LibtestSuite::for_hosts(
        "acacia-dev",
        CargoTestTarget::Bin("acacia-dev"),
        HostExpectations::unix((), ()),
    )
}

fn backend_conformance_suite() -> LibtestSuite {
    LibtestSuite::for_hosts(
        "acacia-dev",
        CargoTestTarget::IntegrationTest("backend_conformance"),
        HostExpectations::new((), (), ()),
    )
}

fn import_format_contract_step() -> Step {
    libtest_step(
        "fast.import-format-contracts",
        "default-feature import format contracts",
        vec!["test", "-p", "acacia-import-cli", "--no-default-features"],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new("acacia-import-cli", CargoTestTarget::Lib),
            LibtestSuite::for_hosts(
                "acacia-import-cli",
                CargoTestTarget::IntegrationTest("import_model"),
                HostExpectations::new((), (), ()),
            ),
            doc_tests_suite("acacia-import-cli", "acacia_import_cli"),
        ],
    )
    // Queues on cargo's artifact-directory lock behind concurrent steps.
    .with_timeout(Duration::from_secs(900))
}

fn editor_lib_suite() -> LibtestSuite {
    LibtestSuite::for_hosts(
        "acacia-editor",
        CargoTestTarget::Lib,
        HostExpectations::unix((), ()),
    )
}

fn editor_package_test_step() -> Step {
    libtest_step(
        "fast.editor-tests",
        "editor crate unit and integration tests",
        vec![
            "test",
            "-p",
            "acacia-editor",
            "--features",
            "import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d",
            "--",
            "--test-threads=1",
        ],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            editor_lib_suite(),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("control_parity"))
            .unix_only(),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("headless_panel_consumer"))
            .unix_only(),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("hud_corpus_round_trip"))
            .unix_only(),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("ux_snapshots"))
            .unix_only(),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("workflows"))
            .unix_only(),
            doc_tests_suite("acacia-editor", "acacia_editor"),
        ],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
    .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
    .with_env("RUST_TEST_THREADS", "1")
    // Serial by necessity, so the budget scales with the test count rather than
    // with the machine. The lib target alone is 875 tests in 172s, and it is one
    // of seven; the old 240s left no room for the other six and killed the run
    // mid-suite, which is why its failures could never be read. The extra
    // headroom past that absorbs queueing on cargo's artifact-directory lock
    // while concurrent steps hold it.
    .with_timeout(Duration::from_secs(1_200))
}

fn editor_runtime_package_test_step() -> Step {
    libtest_step(
        "fast.editor-runtime-tests",
        "editor runtime ordinary tests",
        vec!["test", "-p", "acacia-editor-runtime"],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new("acacia-editor-runtime", CargoTestTarget::Lib),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("editor_play_native_payload"),
            ),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("input_injection"),
            ),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("render_frame"),
            ),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("runtime_api_probe"),
            ),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("scripted_play"),
            ),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("video_presentation"),
            ),
            doc_tests_suite("acacia-editor-runtime", "acacia_editor_runtime"),
        ],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_workspace_env("ACACIA_PLAY_CHILD_PATH", PLAY_CHILD_FIXTURE)
    .requiring_workspace_executable(PLAY_CHILD_FIXTURE)
    .using_exclusive_resource(StepResource::Gpu)
    // Play-mode tests build their graphics from the adapter env, so the step
    // names the class the fleet provides; these tests measure real hardware on
    // every host rather than llvmpipe on some of them.
    .with_env("ACACIA_GPU_TEST_ADAPTER", host_gpu_adapter_class())
    // Concurrent steps share one target directory; the budget covers
    // queueing on cargo's artifact-directory lock, not the tests.
    .with_timeout(Duration::from_secs(1_200))
}

fn editor_play_package_test_step() -> Step {
    libtest_step(
        "fast.editor-play-tests",
        "editor Play protocol and backend equivalence tests",
        vec!["test", "-p", "acacia-editor-play"],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new("acacia-editor-play", CargoTestTarget::Lib),
            doc_tests_suite("acacia-editor-play", "acacia_editor_play"),
        ],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_workspace_env("ACACIA_PLAY_CHILD_PATH", PLAY_CHILD_FIXTURE)
    .requiring_workspace_executable(PLAY_CHILD_FIXTURE)
    .with_env("RUST_TEST_THREADS", "1")
    .with_timeout(Duration::from_secs(1_200))
}

fn editor_host_package_test_step() -> Step {
    libtest_step(
        "fast.editor-host-tests",
        "editor host ordinary tests",
        vec![
            "test",
            "-p",
            "acacia-editor-host",
            "--features",
            "import-worker-fixtures",
            "--lib",
            "--",
            "--test-threads=1",
        ],
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(
            "acacia-editor-host",
            CargoTestTarget::Lib,
        )],
    )
    // These assertions moved out of the shell viewport_render integration
    // test, which required only a unix desktop. They cover world and
    // draw-entry construction rather than pixels, so the suite passes even
    // where the Vulkan driver cannot open a render node.
    .requiring_host(HostPlatform::UnixDesktop)
    .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
    .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
    .with_workspace_env("ACACIA_EDITOR_DOTNET_DIR", EDITOR_DECLARATIONS_DOTNET_DIR)
    .requiring_workspace_artifact(EDITOR_DECLARATIONS_ASSEMBLY)
    .requiring_workspace_artifact(EDITOR_DECLARATIONS_ENGINE)
    .requiring_workspace_artifact(EDITOR_DECLARATIONS_RUNTIME_CONFIG)
    .using_exclusive_resource(StepResource::DotnetOutput)
    .without_env("ACACIA_ENGINE_DIR")
    .with_env("RUST_TEST_THREADS", "1")
    // The serial suite builds and rebuilds authored Rust projects as well as
    // managed plugins; these nested builds are outside the Cargo prewarm.
    .with_timeout(Duration::from_secs(1_800))
}

/// Qualify the handler suites and the executable's stdio/HTTP process tests.
fn editor_mcp_package_test_step() -> Step {
    libtest_step(
        "fast.editor-mcp-tests",
        "MCP protocol tests",
        vec!["test", "-p", "acacia-editor-mcp"],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new(
                "acacia-editor-mcp",
                CargoTestTarget::Bin("acacia-editor-mcp"),
            ),
            LibtestSuite::new(
                "acacia-editor-mcp",
                CargoTestTarget::IntegrationTest("transports"),
            ),
        ],
    )
    // Both transports need a host rather than a toolchain: the stdio suites
    // speak to a stub editor over a Unix domain socket, and the HTTP suite binds
    // a loopback listener on 127.0.0.1:0 and drives it with a real client.
    // UnixDesktop is already the class that states both -- an Apple Silicon
    // macOS or an x86_64 GNU/Linux desktop, each with a Unix socket namespace
    // and a loopback interface -- so the HTTP surface is gated by the
    // requirement the step already carries instead of by a new one.
    .requiring_host(HostPlatform::UnixDesktop)
    // The editor dev-dependency is taken with `import-worker-fixtures`, so the
    // suites that stand a project up need the staged worker on disk.
    .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
    .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
    // Covers queueing on cargo's artifact-directory lock while
    // concurrent steps hold it; the protocol tests finish in seconds.
    .with_timeout(Duration::from_secs(900))
}

fn ecs_package_test_step() -> Step {
    libtest_step(
        "fast.ecs-tests",
        "ECS ordinary tests",
        vec!["test", "-p", "acacia-ecs", "--features", "dimension-2d"],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new("acacia-ecs", CargoTestTarget::Lib),
            LibtestSuite::new(
                "acacia-ecs",
                CargoTestTarget::IntegrationTest("integration"),
            ),
            LibtestSuite::new(
                "acacia-ecs",
                CargoTestTarget::IntegrationTest("transform_2d"),
            ),
            doc_tests_suite("acacia-ecs", "acacia_ecs"),
        ],
    )
    // `dimension-2d` is what the generated breadth row selected, and it is the
    // only configuration in which Cargo builds the `transform_2d` target at
    // all; dropping it would silently drop that suite.
    // Concurrent steps share one target directory, so the budget covers
    // queueing on cargo's artifact-directory lock, not the tests.
    .with_timeout(Duration::from_secs(900))
}

fn script_rs_package_test_step(parallel: bool) -> Step {
    let (id, label, executor) = if parallel {
        (
            "fast.script-rs-parallel-tests",
            "Rust scripting parallel executor tests",
            "parallel",
        )
    } else {
        (
            "fast.script-rs-tests",
            "Rust scripting sequential executor tests",
            "sequential",
        )
    };
    let mut args = vec![
        "test",
        "-p",
        "acacia-script-rs",
        "--lib",
        "--test",
        "plugin",
        "--test",
        "data_only",
    ];
    if parallel {
        args.extend(["--features", "acacia-ecs/parallel"]);
    }
    args.extend(["--", "--include-ignored"]);
    libtest_step(
        id,
        label,
        args,
        LibtestSelection::new(None, false, false).with_include_ignored(true),
        vec![
            LibtestSuite::new("acacia-script-rs", CargoTestTarget::Lib),
            LibtestSuite::new(
                "acacia-script-rs",
                CargoTestTarget::IntegrationTest("plugin"),
            ),
            LibtestSuite::new(
                "acacia-script-rs",
                CargoTestTarget::IntegrationTest("data_only"),
            ),
        ],
    )
    // Separate Cargo invocations prevent workspace feature unification from
    // turning the sequential build into another parallel build. The matrix
    // test asserts this expectation; it never infers it from Rayon's pool size.
    .with_env("ACACIA_TEST_SCRIPT_EXECUTOR", executor)
    // Concurrent steps share one target directory, so the budget covers
    // queueing on cargo's artifact-directory lock, not the tests.
    .with_timeout(Duration::from_secs(900))
}

fn script_rs_doc_test_step() -> Step {
    libtest_step(
        "fast.script-rs-doc-tests",
        "Rust scripting documentation tests",
        vec!["test", "-p", "acacia-script-rs", "--doc"],
        LibtestSelection::new(None, false, false),
        vec![doc_tests_suite("acacia-script-rs", "acacia_script_rs")],
    )
    .with_timeout(Duration::from_secs(900))
}

fn physics_3d_rapier_test_step() -> Step {
    libtest_step(
        "physics.3d-rapier",
        "physics 3D rapier backend phase-gate tests",
        vec!["test", "-p", "acacia-physics3d-rapier"],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new("acacia-physics3d-rapier", CargoTestTarget::Lib),
            LibtestSuite::new(
                "acacia-physics3d-rapier",
                CargoTestTarget::IntegrationTest("ffi_rigidbody"),
            ),
            LibtestSuite::new(
                "acacia-physics3d-rapier",
                CargoTestTarget::IntegrationTest("physics_phase_gate"),
            ),
            doc_tests_suite("acacia-physics3d-rapier", "acacia_physics3d_rapier"),
        ],
    )
    .with_timeout(Duration::from_secs(300))
}

fn physics_2d_rapier_test_step() -> Step {
    libtest_step(
        "physics.2d-rapier",
        "physics 2D rapier backend phase-gate tests",
        vec!["test", "-p", "acacia-physics2d-rapier"],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new("acacia-physics2d-rapier", CargoTestTarget::Lib),
            LibtestSuite::new(
                "acacia-physics2d-rapier",
                CargoTestTarget::IntegrationTest("ffi_gravity"),
            ),
            LibtestSuite::new(
                "acacia-physics2d-rapier",
                CargoTestTarget::IntegrationTest("physics2d_phase_gate"),
            ),
            doc_tests_suite("acacia-physics2d-rapier", "acacia_physics2d_rapier"),
        ],
    )
    .with_timeout(Duration::from_secs(300))
}

fn node_featureless_test_step() -> Step {
    libtest_step(
        "isolation.node-featureless-tests",
        "node scripting-off tests",
        vec![
            "test",
            "-p",
            "acacia-node",
            "--no-default-features",
            "--features",
            "std",
        ],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new("acacia-node", CargoTestTarget::Lib),
            LibtestSuite::new(
                "acacia-node",
                CargoTestTarget::IntegrationTest("dimension_boundary"),
            ),
            doc_tests_suite("acacia-node", "acacia_node"),
        ],
    )
    .with_timeout(Duration::from_secs(180))
}

fn empty_libtest_suite(package: &'static str, target: CargoTestTarget) -> LibtestSuite {
    LibtestSuite::new(package, target)
}

fn doc_tests_suite(package: &'static str, crate_name: &'static str) -> LibtestSuite {
    empty_libtest_suite(package, CargoTestTarget::DocTests(crate_name))
}

fn library_and_docs_suites(package: &'static str, crate_name: &'static str) -> Vec<LibtestSuite> {
    vec![
        LibtestSuite::new(package, CargoTestTarget::Lib),
        doc_tests_suite(package, crate_name),
    ]
}

fn editor_filtered_suites() -> Vec<LibtestSuite> {
    vec![
        LibtestSuite::new("acacia-editor", CargoTestTarget::Lib),
        empty_libtest_suite(
            "acacia-editor",
            CargoTestTarget::IntegrationTest("hud_corpus_round_trip"),
        ),
        empty_libtest_suite(
            "acacia-editor",
            CargoTestTarget::IntegrationTest("headless_panel_consumer"),
        ),
    ]
}

fn tilemap_filtered_lib_suite() -> Vec<LibtestSuite> {
    vec![LibtestSuite::new("acacia-tilemap", CargoTestTarget::Lib)]
}

fn dev_filtered_bin_suites() -> Vec<LibtestSuite> {
    vec![
        LibtestSuite::new("acacia-dev", CargoTestTarget::Bin("acacia-dev")),
        empty_libtest_suite(
            "acacia-dev",
            CargoTestTarget::IntegrationTest("backend_conformance"),
        ),
        empty_libtest_suite(
            "acacia-dev",
            CargoTestTarget::IntegrationTest("dependency_contract"),
        ),
        empty_libtest_suite(
            "acacia-dev",
            CargoTestTarget::IntegrationTest("net_impairment"),
        ),
        empty_libtest_suite(
            "acacia-dev",
            CargoTestTarget::IntegrationTest("command_help"),
        ),
        empty_libtest_suite("acacia-dev", CargoTestTarget::IntegrationTest("mutants")),
        empty_libtest_suite("acacia-dev", CargoTestTarget::IntegrationTest("run_steps")),
    ]
}

pub(crate) fn window_steps() -> Vec<Step> {
    vec![
        nextest_step(
            "fast.window-library",
            "window backend library tests",
            vec!["nextest", "run", "-p", "acacia-winit", "--lib"],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new("acacia-winit", CargoTestTarget::Lib)],
        )
        .with_timeout(Duration::from_secs(600)),
        libtest_step(
            "fast.window-docs",
            "window backend documentation tests",
            vec!["test", "-p", "acacia-winit", "--doc"],
            LibtestSelection::new(None, false, false),
            vec![doc_tests_suite("acacia-winit", "acacia_winit")],
        )
        .with_timeout(Duration::from_secs(600)),
    ]
}

fn play_child_package_test_step() -> Step {
    libtest_step(
        "fast.play-child-tests",
        "Play child protocol and manifest tests",
        vec!["test", "-p", "acacia-play-child"],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new("acacia-play-child", CargoTestTarget::Lib),
            LibtestSuite::new(
                "acacia-play-child",
                CargoTestTarget::Bin("acacia-play-child"),
            ),
            LibtestSuite::new(
                "acacia-play-child",
                CargoTestTarget::IntegrationTest("project_play"),
            ),
            doc_tests_suite("acacia-play-child", "acacia_play_child"),
        ],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(1200))
}

fn linked_project_play_step() -> Step {
    libtest_step(
        "editor.project-play",
        "Project Rust script build, rebuild, and selection",
        vec![
            "test",
            "-p",
            "acacia-play-child",
            "--test",
            "project_play",
            "multiple_scripts_rebuild_and_project_switch_run_the_selected_code",
            "--",
            "--ignored",
            "--exact",
            "--test-threads=1",
        ],
        LibtestSelection::new(
            Some("multiple_scripts_rebuild_and_project_switch_run_the_selected_code"),
            true,
            true,
        ),
        vec![LibtestSuite::new(
            "acacia-play-child",
            CargoTestTarget::IntegrationTest("project_play"),
        )],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .using_exclusive_resource(StepResource::ProjectPlayBuild)
    .no_cache()
    .with_timeout(Duration::from_secs(3600))
}
