pub(crate) fn gpu_steps() -> Vec<Step> {
    let mut steps = gpu_runtime_steps();
    steps.extend(gpu_readback_steps());
    steps.extend(gpu_shell_steps());
    steps
}

pub(crate) fn gpu_runtime_steps() -> Vec<Step> {
    vec![Step::command(
        "runtime offscreen render tests",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            "render_frame",
            "--",
            "--ignored",
        ],
    )
    .with_timeout(Duration::from_secs(600))
    .no_cache()]
}

pub(crate) fn gpu_readback_steps() -> Vec<Step> {
    vec![
        Step::command(
            "GPU texture readback tests",
            "cargo",
            vec!["test", "-p", "acacia-gpu", "--test", "texture_readback"],
        )
        .with_timeout(Duration::from_secs(180))
        .no_cache(),
        Step::command(
            "GPU ordered compute-copy-readback contract",
            "cargo",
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
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(300))
        .no_cache(),
    ]
}

pub(crate) fn gpu_shell_steps() -> Vec<Step> {
    vec![Step::command(
        "shell viewport model tests",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-shell",
            "--test",
            "viewport_render",
        ],
    )
    .with_timeout(Duration::from_secs(600))
    .no_cache()]
}

pub(crate) fn ui_linux_steps() -> Vec<Step> {
    vec![
        Step::ui(
            "Linux KDE GUI preflight",
            UiPlatform::LinuxKde,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-dev",
                "tests::linux_ui_preflight",
                "--",
                "--ignored",
                "--exact",
            ],
        )
        .with_timeout(Duration::from_secs(60)),
        Step::ui(
            "Linux KDE viewport render readback",
            UiPlatform::LinuxKde,
            "cargo",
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
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
        Step::ui(
            "Linux KDE viewport resize readback",
            UiPlatform::LinuxKde,
            "cargo",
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
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
    ]
}

pub(crate) fn ui_mac_steps() -> Vec<Step> {
    vec![
        Step::ui(
            "macOS GUI preflight",
            UiPlatform::MacOs,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-dev",
                "tests::mac_ui_preflight",
                "--",
                "--ignored",
                "--exact",
            ],
        )
        .with_timeout(Duration::from_secs(60))
        .no_cache(),
        Step::ui(
            "macOS native editor window automation",
            UiPlatform::MacOs,
            "cargo",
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
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(900))
        .no_cache(),
        Step::ui(
            "macOS viewport render readback",
            UiPlatform::MacOs,
            "cargo",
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
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240))
        .no_cache(),
        Step::ui(
            "macOS viewport resize readback",
            UiPlatform::MacOs,
            "cargo",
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
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240))
        .no_cache(),
    ]
}

pub(crate) fn dogfood_steps() -> Vec<Step> {
    vec![Step::command(
        "backend client/server conformance",
        "cargo",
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
    )
    .requiring_host(HostPlatform::LinuxX86_64)
    .with_env("RUST_TEST_THREADS", "1")
    .with_timeout(Duration::from_secs(1_800))
    .no_cache()]
}

pub(crate) fn dogfood_runtime_steps() -> Vec<Step> {
    vec![
        coreclr_no_run_step("CoreCLR runtime API probe compile", "runtime_api_probe"),
        isolated_coreclr_step(
            "CoreCLR runtime API probe",
            "runtime_api_probe",
            "runtime_window_input_and_asset_server_apis",
        ),
    ]
}
