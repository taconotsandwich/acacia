/// The steps every platform tier extends. A step pinned to a single host cannot
/// live here: neither `Mac` nor `Linux` tolerates an `Unavailable` step, so a
/// host-pinned member makes the other platform's tier structurally red. Such a
/// step is extended by the tiers that can actually reach it, as `dogfood_steps`
/// is below.
/// A step naming a GPU adapter class cannot live here either, because the class
/// a tier can satisfy is a property of the tier's host, not of the shared
/// baseline.
pub(crate) fn headless_validation_steps() -> Vec<Step> {
    let mut steps = fast_steps();
    steps.extend(editor_steps());
    steps.extend(replay_steps());
    steps.extend(ui_doc_steps());
    steps.extend(input_steps());
    steps.extend(viewport_steps());
    steps.extend(tilemap_steps());
    steps.extend(physics_steps());
    steps.extend(acceptance_steps());
    steps.extend(coreclr_steps());
    steps.extend(dogfood_runtime_steps());
    steps.extend(feature_isolation_steps());
    dedup_steps(steps)
}

pub(crate) fn all_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(gpu_steps());
    steps.extend(dogfood_steps());
    steps.extend(quality_steps());
    steps.extend(ui_linux_steps());
    steps.extend(ui_mac_steps());
    steps.extend(breadth_steps());
    steps.extend(release_steps());
    dedup_steps(steps)
}

pub(crate) fn mac_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(gpu_steps());
    steps.extend(quality_steps());
    steps.extend(ui_mac_steps());
    steps.extend(breadth_steps());
    dedup_steps(steps)
}

pub(crate) fn linux_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(gpu_software_steps());
    steps.extend(dogfood_steps());
    steps.extend(quality_steps());
    steps.extend(ui_linux_steps());
    dedup_steps(steps)
}

pub(crate) fn fast_steps() -> Vec<Step> {
    vec![
        Step::command("fast.rustfmt", "rustfmt check", "cargo", vec!["fmt", "--check"])
            .no_cache()
            .with_timeout(Duration::from_secs(120)),
        Step::command(
            "fast.line-cap",
            "source line cap check",
            "cargo",
            vec!["run", "-p", "acacia-dev", "--", "line-cap"],
        )
        .no_cache()
        .requiring_host(HostPlatform::UnixDesktop)
        // Queues on cargo's artifact-directory lock behind concurrent steps;
        // the check itself is seconds.
        .with_timeout(Duration::from_secs(900)),
        Step::command(
            "fast.game-cli-clippy",
            "game CLI baseline clippy",
            "cargo",
            vec![
                "clippy",
                "--no-deps",
                "-p",
                "acacia-cli",
                "--all-targets",
            ],
        )
        .no_cache()
        // Clippy builds under the shared artifact-directory lock alongside
        // concurrent steps; the budget covers compile plus queue.
        .with_timeout(Duration::from_secs(1_200)),
        Step::command(
            "fast.dev-cli-clippy",
            "dev tooling baseline clippy",
            "cargo",
            vec![
                "clippy",
                "--no-deps",
                "-p",
                "acacia-dev",
                "--all-targets",
            ],
        )
        .no_cache()
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(1_200)),
        Step::command(
            "fast.editor-clippy",
            "editor baseline clippy",
            "cargo",
            vec![
                "clippy",
                "--no-deps",
                "-p",
                "acacia-editor",
                "-p",
                "acacia-editor-runtime",
                "-p",
                "acacia-editor-mcp",
                "--all-targets",
            ],
        )
        .no_cache()
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(1_200)),
        dev_test_step(),
        import_fixture_worker_step(),
        import_format_contract_step(),
        libtest_step(
            "fast.sprite-atlas-option-rejection",
            "sprite atlas option rejection contract",
            vec![
                "test",
                "-p",
                "acacia-import",
                "--lib",
                "sprite_atlas_importer::tests::unsupported_atlas_options_are_rejected_instead_of_ignored",
                "--",
                "--exact",
            ],
            LibtestSelection::new(
                Some(
                    "sprite_atlas_importer::tests::unsupported_atlas_options_are_rejected_instead_of_ignored",
                ),
                true,
                false,
            ),
            vec![LibtestSuite::new(
                "acacia-import",
                CargoTestTarget::Lib,
                vec![
                    "sprite_atlas_importer::tests::unsupported_atlas_options_are_rejected_instead_of_ignored",
                ]
            )],
        )
        // Queues on cargo's artifact-directory lock behind concurrent steps.
        .with_timeout(Duration::from_secs(900)),
        editor_package_test_step(),
        editor_runtime_package_test_step(),
        editor_host_package_test_step(),
        libtest_step(
            "fast.managed-engine-sniff",
            "editor managed engine assembly sniff",
            vec![
                "test",
                "-p",
                "acacia-engine-packages",
                "--lib",
                "managed::tests::",
            ],
            LibtestSelection::new(Some("managed::tests::"), false, false),
            vec![LibtestSuite::new(
                "acacia-engine-packages",
                CargoTestTarget::Lib,
                vec![
                    "managed::tests::accepts_managed_pe_with_exact_editor_engine_identity",
                    "managed::tests::rejects_marker_text_disguised_as_a_dll",
                    "managed::tests::rejects_managed_engine_without_reload_bridge",
                    "managed::tests::rejects_reload_bridge_from_another_assembly",
                    "managed::tests::path_validator_fails_closed_for_missing_and_truncated_files",
                ]
            )],
        )
        // Concurrent steps share one target directory and serialize on
        // cargo's artifact-directory lock; the budget covers the wait, the
        // test itself runs in seconds.
        .with_timeout(Duration::from_secs(900)),
        libtest_step(
            "fast.runtime-pending-script-diagnostics",
            "runtime pending-script diagnostic contract",
            vec![
                "test",
                "-p",
                "acacia-runtime",
                "--no-default-features",
                "--features",
                "scripting-rs",
                "--lib",
                "pending_script_diagnostics::tests::",
            ],
            LibtestSelection::new(
                Some("pending_script_diagnostics::tests::"),
                false,
                false,
            ),
            vec![LibtestSuite::new(
                "acacia-runtime",
                CargoTestTarget::Lib,
                vec![
                    "pending_script_diagnostics::tests::boot_and_frame_passes_report_one_unroutable_script_once",
                    "pending_script_diagnostics::tests::boot_warns_once_and_skips_an_unroutable_authored_script",
                    "pending_script_diagnostics::tests::changed_or_cleared_diagnostic_reports_again",
                    "pending_script_diagnostics::tests::quarantined_pending_script_fields_survive_for_retry",
                    "pending_script_diagnostics::tests::stable_unroutable_pending_script_reports_exactly_one_warning_over_three_frames",
                    "pending_script_diagnostics::tests::unrelated_warning_does_not_match_the_pending_script_diagnostic_contract",
                    "pending_script_diagnostics::tests::unroutable_pending_script_does_not_stop_later_systems",
                    "pending_script_diagnostics::tests::unroutable_pending_script_fields_survive_for_retry",
                ]
            )],
        )
        // Queues on cargo's artifact-directory lock behind concurrent steps.
        .with_timeout(Duration::from_secs(900)),
        libtest_step(
            "fast.editor-shell-tests",
            "editor shell unit tests",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--bin",
                "acacia-editor-shell",
                "--features",
                "import-worker-fixtures",
                "--",
                "--test-threads=1",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-editor-shell",
                CargoTestTarget::Bin("acacia-editor-shell"),
                vec![
                    "tests::help_text_is_stable",
                    "app::screenshot_harness::callback::headless_slint_callbacks_drive_exact_product_state_transitions",
                    "app::tests::floating_wiring::every_panel_action_is_installed_through_the_shared_action_surface",
                    "app::tests::inspector_wiring::equal_value_selection_swap_keeps_edits_on_the_captured_identity",
                    "app::tests::inspector_wiring::inspector_authoring_matches_the_shared_world_driver_contract",
                    "app::tests::inspector_wiring::missing_inspector_target_fails_without_mutating_the_live_selection",
                    "viewport::presentation_tests::device_loss_freezes_the_last_completed_frame_instead_of_black",
                    "viewport::presentation_tests::live_presentation_is_one_cpu_readback_not_an_imported_gpu_texture",
                ]
            )
            .with_expected_ignored(vec![
                "app::screenshot_harness::build::render_build_panel_screenshot",
                "app::screenshot_harness::editor::render_editor_screenshot",
            ])
            .unix_only(),
            ],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
        .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
        .with_env("RUST_TEST_THREADS", "1")
        // Viewport tests build their graphics from the adapter env, so the
        // step names the class the fleet provides; these tests measure real
        // hardware on every host rather than llvmpipe on some of them.
        .with_env("ACACIA_GPU_TEST_ADAPTER", host_gpu_adapter_class())
        // Serial tests plus queueing on cargo's artifact-directory lock while
        // concurrent steps hold it; the largest budget in the tier because
        // both costs land on this one step.
        .with_timeout(Duration::from_secs(1_800)),
        editor_cli_test_step(),
        libtest_step(
            "fast.editor-mcp-tests",
            "MCP protocol tests",
            vec!["test", "-p", "acacia-editor-mcp"],
            LibtestSelection::new(None, false, false).with_package_wide(true),
            vec![LibtestSuite::new(
                "acacia-editor-mcp",
                CargoTestTarget::Bin("acacia-editor-mcp"),
                vec!["tests::initialize_echoes_protocol_version_and_advertises_tools"]
            )
            ],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
        .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
        // Covers queueing on cargo's artifact-directory lock while
        // concurrent steps hold it; the protocol tests finish in seconds.
        .with_timeout(Duration::from_secs(900)),
        managed_native_ffi_step(),
        dotnet_engine_test_step(),
        dotnet_browser_network_test_step(),
        Step::command(
            "fast.dotnet-input-package-build",
            "C# Engine input-only package build",
            "dotnet",
            vec![
                "build",
                "dotnet/Acacia/Engine/Acacia.Engine.csproj",
                "--nologo",
                "--artifacts-path",
                "target/acacia-dev/managed-package-window-absent",
                "-p:AcaciaEnginePackageDefines=ACACIA_ENGINE_PACKAGE_ACACIA_CORE%3BACACIA_ENGINE_PACKAGE_ACACIA_INPUT",
            ],
        )
        .with_artifact_evidence()
        .producing_workspace_artifact(
            "target/acacia-dev/managed-package-window-absent/bin/Acacia.Engine/debug/Acacia.Engine.dll",
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "fast.dotnet-render-package-build",
            "C# Engine render-only package build",
            "dotnet",
            vec![
                "build",
                "dotnet/Acacia/Engine/Acacia.Engine.csproj",
                "--nologo",
                "--artifacts-path",
                "target/acacia-dev/managed-package-render-only",
                "-p:AcaciaEnginePackageDefines=ACACIA_ENGINE_PACKAGE_ACACIA_CORE%3BACACIA_ENGINE_PACKAGE_ACACIA_RENDERING",
            ],
        )
        .with_artifact_evidence()
        .producing_workspace_artifact(
            "target/acacia-dev/managed-package-render-only/bin/Acacia.Engine/debug/Acacia.Engine.dll",
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "fast.dotnet-window-package-build",
            "C# Engine window package build",
            "dotnet",
            vec![
                "build",
                "dotnet/Acacia/Engine/Acacia.Engine.csproj",
                "--nologo",
                "--artifacts-path",
                "target/acacia-dev/managed-package-window-present",
                "-p:AcaciaEnginePackageDefines=ACACIA_ENGINE_PACKAGE_ACACIA_CORE%3BACACIA_ENGINE_PACKAGE_ACACIA_INPUT%3BACACIA_ENGINE_PACKAGE_ACACIA_RENDERING%3BACACIA_ENGINE_PACKAGE_ACACIA_WINDOW",
            ],
        )
        .with_artifact_evidence()
        .producing_workspace_artifact(
            "target/acacia-dev/managed-package-window-present/bin/Acacia.Engine/debug/Acacia.Engine.dll",
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "fast.dotnet-package-surface",
            "C# Engine package surface verification",
            "dotnet",
            vec![
                "run",
                "--project",
                "dotnet/Acacia/Engine/PackageSurfaceVerifier/PackageSurfaceVerifier.csproj",
                "--",
                "target/acacia-dev/managed-package-window-absent/bin/Acacia.Engine/debug/Acacia.Engine.dll",
                "target/acacia-dev/managed-package-render-only/bin/Acacia.Engine/debug/Acacia.Engine.dll",
                "target/acacia-dev/managed-package-window-present/bin/Acacia.Engine/debug/Acacia.Engine.dll",
            ],
        )
        .with_artifact_evidence()
        .requiring_workspace_artifact(
            "target/acacia-dev/managed-package-window-absent/bin/Acacia.Engine/debug/Acacia.Engine.dll",
        )
        .requiring_workspace_artifact(
            "target/acacia-dev/managed-package-render-only/bin/Acacia.Engine/debug/Acacia.Engine.dll",
        )
        .requiring_workspace_artifact(
            "target/acacia-dev/managed-package-window-present/bin/Acacia.Engine/debug/Acacia.Engine.dll",
        )
        .with_timeout(Duration::from_secs(300)),
        dotnet_editor_test_step(),
        Step::command(
            "fast.dotnet-tool-restore",
            "pinned dotnet tool restore",
            "dotnet",
            vec!["tool", "restore"],
        )
        .no_cache()
        .with_timeout(Duration::from_secs(300)),
        dotnet_weaver_test_step().after("fast.dotnet-tool-restore"),
        Step::command(
            "fast.bindgen-consistency",
            "generated FFI binding consistency",
            "cargo",
            vec!["run", "-p", "acacia-dev", "--", "check-bindgen"],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        // Run-shaped steps build the unpinned dev binary and queue on cargo's
        // artifact-directory lock behind whichever concurrent steps hold it,
        // so the budget covers the queue, not the check.
        .with_timeout(Duration::from_secs(1_200)),
        Step::command(
            "fast.engine-package-sync",
            "engine package catalog consistency",
            "cargo",
            vec![
                "run",
                "-p",
                "acacia-dev",
                "--",
                "engine-package-sync",
                "--check",
            ],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        // Same artifact-lock queueing as the bindgen step above.
        .with_timeout(Duration::from_secs(1_200)),
    ]
}

pub(crate) fn tilemap_steps() -> Vec<Step> {
    vec![
        libtest_step(
            "tilemap.visible-range",
            "tilemap visible range tests",
            vec!["test", "-p", "acacia-tilemap", "--lib", "visible_range"],
            LibtestSelection::new(Some("visible_range"), false, false),
            tilemap_filtered_lib_suite(vec![
                "visible_range::tests::iso_visible_range_brute_force_covers_intersecting_cells",
            ]),
        )
        .with_timeout(Duration::from_secs(180)),
        libtest_step(
            "tilemap.frame-prep",
            "tilemap frame prep tests",
            vec!["test", "-p", "acacia-tilemap", "--lib", "frame_prep"],
            LibtestSelection::new(Some("frame_prep"), false, false),
            tilemap_filtered_lib_suite(vec![
                "frame_prep::tests::empty_tilemap_yields_no_collected_draw",
            ]),
        )
        .with_timeout(Duration::from_secs(180)),
        libtest_step(
            "tilemap.isometric-picking",
            "tilemap isometric picking tests",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--lib",
                "isometric_cell_from_local_picks_the_containing_diamond",
            ],
            LibtestSelection::new(
                Some("isometric_cell_from_local_picks_the_containing_diamond"),
                false,
                false,
            ),
            tilemap_filtered_lib_suite(vec![
                "tilemap::tests::isometric_cell_from_local_picks_the_containing_diamond",
            ]),
        )
        .with_timeout(Duration::from_secs(180)),
        libtest_step(
            "tilemap.viewport-end-to-end",
            "tilemap end-to-end viewport tests",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "end_to_end",
                "--features",
                "render",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-tilemap",
                CargoTestTarget::IntegrationTest("end_to_end"),
                vec!["tilemap_plugins_drive_a_visible_tilemap_through_one_frame"]
            )
            ],
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "tilemap.collision-integration",
            "tilemap collision integration tests",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "collision_integration",
                "--features",
                "physics-2d",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-tilemap",
                CargoTestTarget::IntegrationTest("collision_integration"),
                vec!["mixed_pattern_covers_every_solid_tile_and_misses_every_empty"]
            )
            ],
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "tilemap.collision-invalidation",
            "tilemap collision invalidation tests",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "collision_invalidation",
                "--features",
                "physics-2d",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-tilemap",
                CargoTestTarget::IntegrationTest("collision_invalidation"),
                vec![
                    "custom_polygons_remain_one_child_per_tile_across_chunks",
                    "edit_on_first_cell_of_next_chunk_regenerates_that_chunk_only",
                    "full_dependencies_and_bulk_data_replace_all_children",
                    "one_boundary_edit_preserves_unaffected_chunk_ids_and_geometry",
                ]
            )],
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "tilemap.shader-parse",
            "tilemap shader parse tests",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "shader_parse",
                "--features",
                "shader-authoring",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-tilemap",
                CargoTestTarget::IntegrationTest("shader_parse"),
                vec!["registry_covers_the_tilemap_shader"]
            )
            ],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

pub(crate) fn physics_steps() -> Vec<Step> {
    vec![
        libtest_step(
            "physics.3d-api",
            "physics 3D API tests",
            vec!["test", "-p", "acacia-physics3d"],
            LibtestSelection::new(None, false, false).with_package_wide(true),
            library_and_docs_suites(
                "acacia-physics3d",
                "acacia_physics3d",
                vec!["components::character::tests::character_shape_variants"],
            ),
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "physics.3d-ffi",
            "physics 3D FFI domain tests",
            vec![
                "test",
                "-p",
                "acacia-physics3d",
                "--no-default-features",
                "--features",
                "ffi",
                "--test",
                "ffi",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-physics3d",
                CargoTestTarget::IntegrationTest("ffi"),
                vec!["character::character_move_dead_entity_returns_entity_dead"]
            )
            ],
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "physics.2d-api",
            "physics 2D API tests",
            vec!["test", "-p", "acacia-physics2d"],
            LibtestSelection::new(None, false, false).with_package_wide(true),
            library_and_docs_suites(
                "acacia-physics2d",
                "acacia_physics2d",
                vec!["components::character::tests::character_shape_variants"],
            ),
        )
        .with_timeout(Duration::from_secs(240)),
        libtest_step(
            "physics.2d-ffi",
            "physics 2D FFI domain tests",
            vec![
                "test",
                "-p",
                "acacia-physics2d",
                "--no-default-features",
                "--features",
                "ffi",
                "--test",
                "ffi",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-physics2d",
                CargoTestTarget::IntegrationTest("ffi"),
                vec!["physics::collider_props_2d_round_trip"]
            )
            ],
        )
        .with_timeout(Duration::from_secs(240)),
        physics_3d_rapier_test_step(),
        physics_2d_rapier_test_step(),
    ]
}
