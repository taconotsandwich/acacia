pub(crate) fn gpu_steps() -> Vec<Step> {
    let mut steps = gpu_runtime_steps();
    steps.extend(gpu_readback_steps());
    steps.extend(gpu_shell_steps());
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
            "--ignored",
        ],
        "gpu-adapter",
        None,
        vec![],
        1,
    )
    .with_timeout(Duration::from_secs(600))
    .no_cache()]
}

pub(crate) fn gpu_readback_steps() -> Vec<Step> {
    vec![
        required_libtest_step(
            "gpu.texture-readback",
            "GPU texture readback tests",
            vec!["test", "-p", "acacia-gpu", "--test", "texture_readback"],
            "gpu-adapter",
            None,
            vec![],
            1,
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
                "--ignored",
                "--exact",
                "--test-threads=1",
                "--nocapture",
            ],
            "gpu-adapter",
            Some(
                "headless_tests::ordered_compute_copy_readback_matches_independent_oracle_and_negative_control",
            ),
            vec![
                "headless_tests::ordered_compute_copy_readback_matches_independent_oracle_and_negative_control",
            ],
            1,
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(300))
        .no_cache(),
    ]
}

pub(crate) fn gpu_shell_steps() -> Vec<Step> {
    vec![required_libtest_step(
        "gpu.shell-viewport-model",
        "shell viewport model tests",
        vec![
            "test",
            "-p",
            "acacia-editor-shell",
            "--test",
            "viewport_render",
        ],
        "gpu-adapter",
        None,
        vec![],
        1,
    )
    .with_timeout(Duration::from_secs(600))
    .no_cache()]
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
            Some("tests::linux_ui_preflight"),
            vec!["tests::linux_ui_preflight"],
            1,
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
            Some("reload_world_preserves_editor_camera"),
            vec!["reload_world_preserves_editor_camera"],
            1,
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
                "resize_changes_readback_dimensions",
                "--",
                "--exact",
                "--test-threads=1",
            ],
            Some("resize_changes_readback_dimensions"),
            vec!["resize_changes_readback_dimensions"],
            1,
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
            Some("tests::mac_ui_preflight"),
            vec!["tests::mac_ui_preflight"],
            1,
        )
        .with_timeout(Duration::from_secs(60))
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
            Some("tests::mac_ui_native_editor_smoke"),
            vec!["tests::mac_ui_native_editor_smoke"],
            1,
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
            Some("reload_world_preserves_editor_camera"),
            vec!["reload_world_preserves_editor_camera"],
            1,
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
                "resize_changes_readback_dimensions",
                "--",
                "--exact",
                "--test-threads=1",
            ],
            Some("resize_changes_readback_dimensions"),
            vec!["resize_changes_readback_dimensions"],
            1,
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
        "linux-x86_64-host",
        Some("backend_conformance"),
        vec!["backend_conformance"],
        1,
    )
    .requiring_host(HostPlatform::LinuxX86_64)
    .with_env("RUST_TEST_THREADS", "1")
    .with_timeout(Duration::from_secs(1_800))
    .no_cache()]
}

pub(crate) fn dogfood_runtime_steps() -> Vec<Step> {
    vec![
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
    ]
}
