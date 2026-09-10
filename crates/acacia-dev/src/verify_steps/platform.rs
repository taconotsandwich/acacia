// Every verify host has a hardware adapter: macOS workstations through Metal
// and the linux build box through its discrete GPU. The `gpu.*` catalog is
// pinned to a hardware adapter and extended by `mac` and `all`; `linux` extends
// the software rewrite of the same catalog through `gpu_software_steps`. Steps
// outside these catalogs whose tests read the adapter env pin the hardware
// class the fleet provides. These steps carry no `ACACIA_REQUIRE_GPU`, so on a
// host without a hardware adapter their tests take the optional-probe path and
// skip rather than fail; such a host measures nothing here instead of measuring
// llvmpipe.
pub(crate) fn host_gpu_adapter_class() -> &'static str {
    "hardware"
}

// A GPU gate is a step whose evidence demands an adapter. The gpu catalogs also
// list the build prerequisites their gates consume, and those are not gates.
pub(crate) fn is_gpu_gate(step: &Step) -> bool {
    step.evidence_policy.required_capability() == Some(RequiredCapabilityKind::GpuAdapter)
}

pub(crate) fn gpu_steps() -> Vec<Step> {
    let mut steps = gpu_runtime_steps();
    steps.extend(gpu_readback_steps());
    steps.extend(gpu_suite_steps());
    steps.extend(gpu_inventory_steps());
    steps.extend(gpu_shell_steps());
    steps.extend(project_rendering_test_steps());
    steps
}

pub(crate) fn gpu_software_steps() -> Vec<Step> {
    let mut steps = gpu_steps();
    for step in &mut steps {
        // The catalog also carries the build prerequisites its gates require;
        // those run no test and pin no adapter.
        if !is_gpu_gate(step) {
            continue;
        }
        let adapter = step
            .env
            .iter_mut()
            .find(|(key, _)| *key == "ACACIA_GPU_TEST_ADAPTER")
            .expect("required GPU steps pin their adapter class");
        adapter.1 = "software";
        // llvmpipe spawns a rasterizer thread pool per process and leaves it
        // parked inside JIT-compiled code; with many software steps running
        // concurrently that oversubscribes the host, and Mesa's exit-time
        // teardown can free the JIT code while a pool thread still sits in it
        // (observed as a post-success SIGSEGV). Zero disables the pool so
        // rasterization stays on the calling thread.
        step.env.push(("LP_NUM_THREADS", "0"));
    }
    steps
}

pub(crate) fn gpu_runtime_steps() -> Vec<Step> {
    vec![required_libtest_step(
        "gpu.runtime-offscreen-render",
        "runtime offscreen render tests",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            "render_frame",
            "--",
        ],
        RequiredCapabilityKind::GpuAdapter,
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(
            "acacia-editor-runtime",
            CargoTestTarget::IntegrationTest("render_frame"))],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(600))
    .no_cache()]
}

pub(crate) fn gpu_readback_steps() -> Vec<Step> {
    vec![
        required_libtest_step(
            "gpu.texture-readback",
            "GPU texture readback tests",
            vec![
                "test",
                "-p",
                "acacia-gpu",
                "--test",
                "texture_readback",
                "--",
            ],
            RequiredCapabilityKind::GpuAdapter,
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-gpu",
                CargoTestTarget::IntegrationTest("texture_readback"))],
        )
        .with_timeout(Duration::from_secs(180))
        .no_cache(),
        required_libtest_step(
            "gpu.ordered-compute-readback",
            "GPU ordered compute-copy-readback contract",
            vec![
                "test",
                "-p",
                "acacia-rhi-wgpu",
                "--lib",
                "headless_tests::ordered_compute_copy_readback_matches_independent_oracle_and_negative_control",
                "--",
                "--exact",
                "--nocapture",
            ],
            RequiredCapabilityKind::GpuAdapter,
            LibtestSelection::new(
                Some(
                    "headless_tests::ordered_compute_copy_readback_matches_independent_oracle_and_negative_control",
                ),
                true,
                false,
            ),
            vec![LibtestSuite::new(
                "acacia-rhi-wgpu",
                CargoTestTarget::Lib)],
        )
        .with_timeout(Duration::from_secs(300))
        .no_cache(),
        // The one step that sees what a video surface actually puts on screen.
        // Presentation converts YUV in a fragment shader, so the conversion is
        // no longer reachable from the decoder's own tests, and nothing about a
        // wrong matrix, a mistaken stride, or a doubled transfer function fails
        // to compile.
        required_libtest_step(
            "gpu.video-presentation",
            "video surface presentation readback",
            vec![
                "test",
                "-p",
                "acacia-editor-runtime",
                "--test",
                "video_presentation",
                "--",
                "--ignored",
                "--nocapture",
            ],
            RequiredCapabilityKind::GpuAdapter,
            LibtestSelection::new(None, false, true),
            vec![LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("video_presentation"))],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_workspace_env(
            "ACACIA_VIDEO_PRESENTATION_ARTIFACT_DIR",
            "target/acacia-dev/video-presentation-readback",
        )
        .with_timeout(Duration::from_secs(600))
        .no_cache(),
    ]
}

pub(crate) fn gpu_shell_steps() -> Vec<Step> {
    vec![
        // `gpu.host-viewport-model` runs the whole acacia-editor-host lib, which
        // includes tests that drive an import worker, so this tier builds one.
        import_fixture_worker_step(),
        required_libtest_step(
        "gpu.shell-viewport-model",
        "shell viewport model tests",
        vec![
            "test",
            "-p",
            "acacia-editor-shell",
            "--test",
            "viewport_render",
            "--features",
            "editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui",
            "--",
        ],
        RequiredCapabilityKind::GpuAdapter,
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(
            "acacia-editor-shell",
            CargoTestTarget::IntegrationTest("viewport_render"))],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        // 966s observed on the software adapter while sharing the host with the
        // rest of the tier; leave headroom for scheduling jitter.
        .with_timeout(Duration::from_secs(1_800))
        .no_cache(),
        required_libtest_step(
            "gpu.host-viewport-model",
            "host viewport model tests",
            vec![
                "test",
                "-p",
                "acacia-editor-host",
                "--features",
                "import-worker-fixtures",
                "--lib",
                "--",
            ],
            RequiredCapabilityKind::GpuAdapter,
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-editor-host",
                CargoTestTarget::Lib
            )],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
        .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
        .with_timeout(Duration::from_secs(600))
        .no_cache(),
        required_libtest_step(
            "gpu.shell-viewport-presentation",
            "shell viewport presentation tests",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--bin",
                "acacia-editor-shell",
                "--features",
                "editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui",
                "viewport::presentation_tests::",
                "--",
            ],
            RequiredCapabilityKind::GpuAdapter,
            LibtestSelection::new(Some("viewport::presentation_tests::"), false, false),
            vec![LibtestSuite::new(
                "acacia-editor-shell",
                CargoTestTarget::Bin("acacia-editor-shell"))],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(600))
        .no_cache(),
    ]
}

pub(crate) fn ui_linux_steps() -> Vec<Step> {
    vec![
        required_ui_libtest_step(
            "ui-linux.preflight",
            "Linux KDE GUI preflight",
            UiPlatform::LinuxKde,
            vec![
                "test",
                "-p",
                "acacia-dev",
                "tests::linux_ui_preflight",
                "--",
                "--ignored",
                "--exact",
            ],
            LibtestSelection::new(Some("tests::linux_ui_preflight"), true, true)
                .with_package_wide(true),
            dev_filtered_bin_suites(),
        )
        .with_timeout(Duration::from_secs(60)),
        required_ui_libtest_step(
            "ui-linux.viewport-render",
            "Linux KDE viewport render readback",
            UiPlatform::LinuxKde,
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "reload_world_preserves_editor_camera",
                "--",
                "--exact",
                "--test-threads=1",
            ],
            LibtestSelection::new(Some("reload_world_preserves_editor_camera"), true, false),
            vec![LibtestSuite::new(
                "acacia-editor-shell",
                CargoTestTarget::IntegrationTest("viewport_render"))],
        )
        .with_env("ACACIA_REQUIRE_GPU", "1")
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
        required_ui_libtest_step(
            "ui-linux.viewport-resize",
            "Linux KDE viewport resize readback",
            UiPlatform::LinuxKde,
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "play_overlay::resize_changes_readback_dimensions",
                "--",
                "--exact",
                "--test-threads=1",
            ],
            LibtestSelection::new(
                Some("play_overlay::resize_changes_readback_dimensions"),
                true,
                false,
            ),
            vec![LibtestSuite::new(
                "acacia-editor-shell",
                CargoTestTarget::IntegrationTest("viewport_render"))],
        )
        .with_env("ACACIA_REQUIRE_GPU", "1")
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
    ]
}

pub(crate) fn ui_mac_steps() -> Vec<Step> {
    vec![
        required_ui_libtest_step(
            "ui-mac.preflight",
            "macOS GUI preflight",
            UiPlatform::MacOs,
            vec![
                "test",
                "-p",
                "acacia-dev",
                "tests::mac_ui_preflight",
                "--",
                "--ignored",
                "--exact",
            ],
            LibtestSelection::new(Some("tests::mac_ui_preflight"), true, true)
                .with_package_wide(true),
            dev_filtered_bin_suites(),
        )
        // The preflight itself only inspects the session, but it still has to
        // reach the test binary, and the runner starts several Cargo steps at
        // once: the budget has to cover waiting for the package cache lock.
        .with_timeout(Duration::from_secs(300))
        .no_cache(),
        required_ui_libtest_step(
            "ui-mac.native-editor-smoke",
            "macOS native editor window automation",
            UiPlatform::MacOs,
            vec![
                "test",
                "-p",
                "acacia-dev",
                "tests::mac_ui_native_editor_smoke",
                "--",
                "--ignored",
                "--exact",
                "--test-threads=1",
            ],
            LibtestSelection::new(Some("tests::mac_ui_native_editor_smoke"), true, true)
                .with_package_wide(true),
            dev_filtered_bin_suites(),
        )
        .with_env("ACACIA_REQUIRE_GPU", "1")
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(900))
        .no_cache(),
        required_ui_libtest_step(
            "ui-mac.viewport-render",
            "macOS viewport render readback",
            UiPlatform::MacOs,
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "reload_world_preserves_editor_camera",
                "--",
                "--exact",
                "--test-threads=1",
            ],
            LibtestSelection::new(Some("reload_world_preserves_editor_camera"), true, false),
            vec![LibtestSuite::new(
                "acacia-editor-shell",
                CargoTestTarget::IntegrationTest("viewport_render"))],
        )
        .with_env("ACACIA_REQUIRE_GPU", "1")
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240))
        .no_cache(),
        required_ui_libtest_step(
            "ui-mac.viewport-resize",
            "macOS viewport resize readback",
            UiPlatform::MacOs,
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "play_overlay::resize_changes_readback_dimensions",
                "--",
                "--exact",
                "--test-threads=1",
            ],
            LibtestSelection::new(
                Some("play_overlay::resize_changes_readback_dimensions"),
                true,
                false,
            ),
            vec![LibtestSuite::new(
                "acacia-editor-shell",
                CargoTestTarget::IntegrationTest("viewport_render"))],
        )
        .with_env("ACACIA_REQUIRE_GPU", "1")
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240))
        .no_cache(),
    ]
}

pub(crate) fn dogfood_steps() -> Vec<Step> {
    vec![required_libtest_step(
        "dogfood.backend-conformance",
        "backend client/server conformance",
        vec![
            "test",
            "--locked",
            "-p",
            "acacia-dev",
            "--test",
            "backend_conformance",
            "backend_conformance",
            "--",
            "--ignored",
            "--exact",
            "--test-threads=1",
            "--nocapture",
        ],
        RequiredCapabilityKind::LinuxX86_64Host,
        LibtestSelection::new(Some("backend_conformance"), true, true),
        vec![LibtestSuite::new(
            "acacia-dev",
            CargoTestTarget::IntegrationTest("backend_conformance"))],
    )
    .requiring_host(HostPlatform::LinuxX86_64)
    // These steps drive `acacia build`, which builds the shared in-repo
    // engine project, so they contend with the dotnet program steps for the
    // same MSBuild intermediate tree.
    .using_exclusive_resource(StepResource::DotnetOutput)
    .with_env("RUST_TEST_THREADS", "1")
    .with_timeout(Duration::from_secs(1_800))
    .no_cache()]
}

pub(crate) fn net_impairment_steps() -> Vec<Step> {
    vec![required_libtest_step(
        "net.impairment",
        "network impairment conformance",
        vec![
            "test",
            "--locked",
            "-p",
            "acacia-dev",
            "--test",
            "net_impairment",
            "net_impairment",
            "--",
            "--ignored",
            "--exact",
            "--test-threads=1",
            "--nocapture",
        ],
        RequiredCapabilityKind::LinuxNetworkIsolation,
        LibtestSelection::new(Some("net_impairment"), true, true),
        vec![LibtestSuite::new(
            "acacia-dev",
            CargoTestTarget::IntegrationTest("net_impairment"))],
    )
    .requiring_host(HostPlatform::LinuxX86_64)
    .using_exclusive_resource(StepResource::DotnetOutput)
    .with_env("RUST_TEST_THREADS", "1")
    .with_timeout(Duration::from_secs(1_800))
    .no_cache()]
}

pub(crate) fn dogfood_runtime_steps() -> Vec<Step> {
    let mut steps = coreclr_fixture_steps();
    steps.extend([
        coreclr_no_run_step(
            "coreclr.runtime-api-probe-compile",
            "CoreCLR runtime API probe compile",
            "runtime_api_probe",
        ),
        isolated_coreclr_step(
            "coreclr.runtime-api-probe",
            "CoreCLR runtime API probe",
            "runtime_api_probe",
            "runtime_window_input_and_asset_server_apis",
        ),
    ]);
    steps
}
