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
            "--ignored",
        ],
        RequiredCapabilityKind::GpuAdapter,
        LibtestSelection::new(None, false, true),
        vec![LibtestSuite::new(
            "acacia-editor-runtime",
            CargoTestTarget::IntegrationTest("render_frame"),
            vec![
                "render_camera_clear_to_image",
                "render_ui_canvas_overlay_to_image",
                "render_cube_geometry_to_image",
            ]
        )],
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
                CargoTestTarget::IntegrationTest("texture_readback"),
                vec![
                    "read_texture_rgba8_strips_row_padding",
                    "runtime_srgb_texture_allocates_srgb_and_roundtrips",
                ]
            )],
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
                "--nocapture",
            ],
            RequiredCapabilityKind::GpuAdapter,
            LibtestSelection::new(
                Some(
                    "headless_tests::ordered_compute_copy_readback_matches_independent_oracle_and_negative_control",
                ),
                true,
                true,
            ),
            vec![LibtestSuite::new(
                "acacia-rhi-wgpu",
                CargoTestTarget::Lib,
                vec![
                    "headless_tests::ordered_compute_copy_readback_matches_independent_oracle_and_negative_control",
                ]
            )],
        )
        .with_timeout(Duration::from_secs(300))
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
            CargoTestTarget::IntegrationTest("viewport_render"),
            vec![
                "editor_viewport_renders_screen_space_overlay_pixels",
                "editor_viewport_renders_screen_space_camera_pixels_in_2d_authoring_view",
                "editor_viewport_renders_world_space_ui_pixels",
                "empty_world_renders_clear_plus_ground_grid",
                "missing_mesh_world_does_not_fake_geometry",
                "camera_move_changes_frame",
                "reload_world_replaces_geometry",
                "reload_world_does_not_accumulate_entities",
                "reload_world_preserves_editor_camera",
                "play_overlay::play_snapshot_overlay_preserves_geometry",
                "play_overlay::play_overlay_applies_live_transform",
                "play_overlay::execute_command_runs_builtins_on_preview_world",
                "play_overlay::resize_changes_readback_dimensions",
                "photometric_exposure::daylight_hides_an_800_lumen_bulb",
                "photometric_exposure::an_interior_exposure_makes_the_same_bulb_dominant",
                "photometric_exposure::unlit_colour_is_identical_across_twelve_stops_of_exposure",
                "photometric_exposure::daylight_exposes_the_lit_surface_rather_than_crushing_it",
            ]
        )],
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
                CargoTestTarget::Lib,
                vec![
                    "viewport_world::app::tests::editor_viewport_registers_imported_animation_components",
                    "viewport_world::app::tests::editor_viewport_app_registers_ui_preview_path",
                    "viewport_world::app::tests::editor_viewport_renders_ui_after_2d_world_before_composite",
                    "viewport_world::app::tests::editor_viewport_installs_video_ui_and_orders_overlays",
                    "viewport_world::app::tests::hydrates_ui_document_assets_from_html_bytes",
                    "viewport_world::app::tests::source_ui_document_replaces_loaded_catalog_handle",
                    "viewport_world::app::tests::styled_ui_canvas_produces_overlay_draw_entries",
                    "viewport_world::app::tests::styled_screen_camera_ui_canvas_produces_camera_draw_entries",
                    "viewport_world::app::tests::editor_viewport_registers_render2d_authored_constructor",
                    "viewport_world::app::tests::game_view_applies_authored_bloom_before_tonemap_preserving_editor_routing",
                    "viewport::navigation_overlay_tests::navigation_overlay_rasterizes_loaded_debug_mesh",
                    "viewport::world_loading::canonical_fragment_tests::animation::canonical_fragment_hydrates_and_refreshes_animation_subassets",
                    "viewport::world_loading::canonical_fragment_tests::canonical_fragment_instance_hydrates_every_member_mesh_and_material",
                ],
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
                CargoTestTarget::Bin("acacia-editor-shell"),
                vec![
                    "viewport::presentation_tests::authoring_guides_are_emitted_as_a_transparent_overlay",
                    "viewport::presentation_tests::device_loss_freezes_the_last_completed_frame_instead_of_black",
                    "viewport::presentation_tests::live_presentation_is_one_cpu_readback_not_an_imported_gpu_texture",
                    "viewport::presentation_tests::resize_releases_the_store_owner_but_keeps_external_rhi_clones_alive",
                ]
            )],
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
            dev_filtered_bin_suites("tests::linux_ui_preflight"),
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
                CargoTestTarget::IntegrationTest("viewport_render"),
                vec!["reload_world_preserves_editor_camera"]
            )],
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
                CargoTestTarget::IntegrationTest("viewport_render"),
                vec!["play_overlay::resize_changes_readback_dimensions"]
            )],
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
            dev_filtered_bin_suites("tests::mac_ui_preflight"),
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
            dev_filtered_bin_suites("tests::mac_ui_native_editor_smoke"),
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
                CargoTestTarget::IntegrationTest("viewport_render"),
                vec!["reload_world_preserves_editor_camera"]
            )],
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
                CargoTestTarget::IntegrationTest("viewport_render"),
                vec!["play_overlay::resize_changes_readback_dimensions"]
            )],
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
            CargoTestTarget::IntegrationTest("backend_conformance"),
            vec!["backend_conformance"]
        )],
    )
    .requiring_host(HostPlatform::LinuxX86_64)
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
