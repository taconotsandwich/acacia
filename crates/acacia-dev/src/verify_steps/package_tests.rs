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
                CargoTestTarget::IntegrationTest("dependency_contract"),
                vec![
                    "editor_mcp_tests_request_only_the_fixture_editor_feature",
                    "runtime_facing_crates_exclude_the_editor",
                ],
                10,
            )
            .with_passed_inventory_digest(
                "808bce2a5254c0b6c71a7799c0c5caeec15438890eac83b98d9eae669b53b45a",
            ),
        ],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_env("RUST_TEST_THREADS", "1")
    .with_timeout(Duration::from_secs(240))
}

fn dev_bin_suite() -> LibtestSuite {
    let required =
        vec!["tests::every_executing_cargo_suite_has_exact_host_outcomes_and_a_sentinel"];
    let ignored = vec![
        "tests::linux_ui_preflight",
        "tests::mac_ui_native_editor_smoke",
        "tests::mac_ui_preflight",
    ];
    LibtestSuite::for_hosts(
        "acacia-dev",
        CargoTestTarget::Bin("acacia-dev"),
        HostExpectations::unix(
            LibtestOutcome::new(required.clone(), 532)
                .with_expected_ignored(ignored.clone())
                .with_passed_inventory_digest(
                    "ff5618ba460d890836d82a396a2c6e738d301e3931b55848a44bbf61fff0fb8b",
                ),
            LibtestOutcome::new(required, 536)
                .with_expected_ignored(ignored)
                .with_passed_inventory_digest(
                    "e32c87969c6e375300bcf869652dfc126f7c437b5c8af86e0d9a61faa5f4f68e",
                ),
        ),
    )
}

fn backend_conformance_suite() -> LibtestSuite {
    LibtestSuite::for_hosts(
        "acacia-dev",
        CargoTestTarget::IntegrationTest("backend_conformance"),
        HostExpectations::new(
            LibtestOutcome::new(Vec::new(), 0),
            LibtestOutcome::new(Vec::new(), 0).with_expected_ignored(vec!["backend_conformance"]),
            LibtestOutcome::new(Vec::new(), 0),
        ),
    )
}

fn import_format_contract_step() -> Step {
    libtest_step(
        "fast.import-format-contracts",
        "default-feature import format contracts",
        vec!["test", "-p", "acacia-import-cli", "--no-default-features"],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new(
                "acacia-import-cli",
                CargoTestTarget::Lib,
                vec!["import_model::tests::stage_external_model_rejects_unsupported_extension"],
                6,
            )
            .with_passed_inventory_digest(
                "700c672ad7a4b8c9ff5410fec4be86bffcebe0d9a740f2afa5a77e933cebf942",
            ),
            LibtestSuite::for_hosts(
                "acacia-import-cli",
                CargoTestTarget::IntegrationTest("import_model"),
                HostExpectations::new(
                    LibtestOutcome::new(vec!["rejects_unsupported_extension"], 3)
                        .with_passed_inventory_digest(
                            "31fa62f359bad396351f48e60b297d3d3aa85dfe85d858dd43bd5b8779f7e0a9",
                        ),
                    LibtestOutcome::new(vec!["rejects_unsupported_extension"], 3)
                        .with_passed_inventory_digest(
                            "31fa62f359bad396351f48e60b297d3d3aa85dfe85d858dd43bd5b8779f7e0a9",
                        ),
                    LibtestOutcome::new(vec!["rejects_unsupported_extension"], 2),
                ),
            ),
            doc_tests_suite("acacia-import-cli", "acacia_import_cli"),
        ],
    )
    .with_timeout(Duration::from_secs(180))
}

fn editor_lib_suite() -> LibtestSuite {
    let common = vec![
        "host::tests::project_packages::host_engine_packages_routes_list_and_write_requested_packages",
        "host::tests::project_packages::host_engine_packages_set_rejects_active_play_without_side_effects",
        "host::tests::project_packages::host_engine_packages_set_rejects_dirty_asset_state_without_side_effects",
        "host::tests::project_packages::host_engine_packages_set_rolls_back_disk_and_session_when_refresh_fails",
        "host::tests::project_packages::host_engine_packages_set_rolls_back_when_candidate_service_rejects_the_registry",
        "host::tests::project_package_recovery::opening_a_project_recovers_pending_manifest_and_import_head_together",
        "host::tests::project_package_transaction::live_committed_recovery_reinstalls_the_stale_session_package_state",
        "host::tests::project_package_transaction::failed_live_recovery_reload_stays_gated_and_retries_without_a_wal",
        "project::package_manifest_refresh::tests::commit_marker_failure_rolls_back_both_persistent_heads",
        "project::package_manifest_refresh::tests::pending_recovery_refuses_to_overwrite_an_external_manifest_edit",
        "project::package_manifest_refresh::pre_wal_tests::pre_wal_io_failure_removes_staging_and_clears_the_write_fence",
        "project::package_manifest_refresh::process_tests::subprocess_readers_cannot_complete_a_mixed_snapshot_and_writers_are_excluded",
        "project::package_manifest_refresh::process_tests::subprocesses_fail_closed_between_head_and_manifest_recovery",
        "project::package_manifest_refresh::fence_recovery_tests::retired_journal_with_failed_fence_clear_retries_without_replaying_commit",
        "protocol::replay::tests::session_log_records_and_replays_exact_responses",
        "viewport::tests::completed_readback_count_survives_when_no_readback_is_pending",
        "viewport::tests::cpu_readback_surface_identifies_its_engine_texture_and_tight_rows",
        "viewport::tests::editor_and_runtime_surfaces_express_distinct_overlay_planes",
        "viewport::tests::pending_readback_does_not_claim_a_completed_frame",
        "viewport::tests::reserved_texture_route_carries_the_texture_store_identity",
        "viewport::tests::rgba8_format_is_exactly_four_bytes_per_pixel",
    ];
    let mut unix = common.clone();
    unix.extend([
        "project::package_manifest_refresh::fence_recovery_tests::cache_root_symlink_cannot_redirect_retired_journal_cleanup",
        "project::package_manifest_refresh::fence_recovery_tests::journal_and_staging_symlinks_cannot_redirect_recovery_cleanup",
    ]);
    let ignored = vec![
        "project::package_manifest_refresh::process_tests::package_refresh_fence_subprocess_helper",
    ];
    LibtestSuite::for_hosts(
        "acacia-editor",
        CargoTestTarget::Lib,
        HostExpectations::unix(
            LibtestOutcome::new(unix.clone(), 861).with_expected_ignored(ignored.clone()),
            LibtestOutcome::new(unix, 861).with_expected_ignored(ignored),
        ),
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
            "import-worker-fixtures,editor-package-acacia-render3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d",
            "--",
            "--test-threads=1",
        ],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            editor_lib_suite(),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("control_parity"),
                vec!["direct_host_and_ndjson_session_have_world_authoring_parity"],
                1,
            )
            .unix_only(),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("headless_panel_consumer"),
                vec![
                    "binds_every_registry_descriptor_to_owned_headless_state",
                    "presentation_panels_hold_both_public_surface_kinds",
                    "registration_rejects_each_single_missing_panel",
                    "route_actions_drive_hint_scoped_panel_projections",
                ],
                4,
            )
            .unix_only(),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("hud_corpus_round_trip"),
                vec!["hud_corpus_round_trip"],
                1,
            )
            .unix_only(),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("ux_snapshots"),
                vec!["routes::route_schema_and_session_replay_ux_contract_snapshot"],
                9,
            )
            .unix_only(),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("workflows"),
                vec!["headless_world::headless_host_world_asset_and_console_routes_workflow"],
                6,
            )
            .unix_only(),
            doc_tests_suite("acacia-editor", "acacia_editor"),
        ],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
    .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
    .with_env("RUST_TEST_THREADS", "1")
    .with_timeout(Duration::from_secs(240))
}

fn editor_runtime_package_test_step() -> Step {
    libtest_step(
        "fast.editor-runtime-tests",
        "editor runtime ordinary tests",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
        ],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::Lib,
                vec![
                    "full::tests::architecture::scripting_app_installs_recurring_pending_script_attach_pass",
                    "full::tests::stepping::controlled_timestep_changes_the_observed_physics_trajectory",
                    "full::tests::stepping::controlled_timestep_rejects_non_physical_values_exactly",
                ],
                70,
            )
            .with_passed_inventory_digest(
                "7dc954559e5b15804ab654d60eac2966f850a94f4fae0d75d9f46e31e4594174",
            ),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("input_injection"),
                vec![],
                0,
            )
            .with_expected_ignored(vec![
                "injected_keys_reach_a_script_via_the_keyboard_api",
            ]),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("mixed_scripted_play"),
                vec![],
                0,
            )
            .with_expected_ignored(vec![
                "managed_and_native_scripts_run_in_one_session",
            ]),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("native_scripted_play"),
                vec![
                    "native_rust_script_enters_play_and_ticks",
                    "native_rust_script_reads_injected_keyboard_input",
                ],
                2,
            ),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("render_frame"),
                vec![],
                0,
            )
            .with_expected_ignored(vec![
                "render_camera_clear_to_image",
                "render_cube_geometry_to_image",
                "render_ui_canvas_overlay_to_image",
            ]),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("runtime_api_probe"),
                vec![],
                0,
            )
            .with_expected_ignored(vec![
                "runtime_window_input_and_asset_server_apis",
            ]),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("scripted_play"),
                vec![],
                0,
            )
            .with_expected_ignored(vec![
                "coreclr_script_executes_and_mutates_transform",
            ]),
            doc_tests_suite("acacia-editor-runtime", "acacia_editor_runtime"),
        ],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(240))
}

fn physics_3d_rapier_test_step() -> Step {
    libtest_step(
        "physics.3d-rapier",
        "physics 3D rapier backend phase-gate tests",
        vec!["test", "-p", "acacia-physics3d-rapier"],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new(
                "acacia-physics3d-rapier",
                CargoTestTarget::Lib,
                vec!["system_tests::step::gravity_moves_dynamic_body_down"],
                146,
            )
            .with_passed_inventory_digest(
                "ab1bfc9655163a4dad3102eb4483fe97ae66621dc028196503148e9bfe8824ed",
            ),
            LibtestSuite::new(
                "acacia-physics3d-rapier",
                CargoTestTarget::IntegrationTest("ffi_rigidbody"),
                vec!["center_of_mass_reads_live_physics_body"],
                7,
            )
            .with_passed_inventory_digest(
                "90a0f6df17595b2acf8ff21f3b3559209d17f0aac8d156c6808bf90b227c44fc",
            ),
            LibtestSuite::new(
                "acacia-physics3d-rapier",
                CargoTestTarget::IntegrationTest("physics_phase_gate"),
                vec!["app_queries::compound_collider_via_app"],
                19,
            )
            .with_passed_inventory_digest(
                "77fb956a53d42f500e9b53de5e6a1fe4e554948793d35af01b3d84bc1db19351",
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
            LibtestSuite::new(
                "acacia-physics2d-rapier",
                CargoTestTarget::Lib,
                vec!["plugin::tests::gravity_pulls_dynamic_body_down"],
                91,
            )
            .with_passed_inventory_digest(
                "10d862116781bf4fa6effa673c1d203ce4f297e118d7b0c54837a5ca72ab86cb",
            ),
            LibtestSuite::new(
                "acacia-physics2d-rapier",
                CargoTestTarget::IntegrationTest("ffi_gravity"),
                vec!["gravity_get_set_default_world"],
                1,
            )
            .with_passed_inventory_digest(
                "c96ac319c58678d7f1e04a917c4ce062cae2093050c5aeea9e841c3642c702ec",
            ),
            LibtestSuite::new(
                "acacia-physics2d-rapier",
                CargoTestTarget::IntegrationTest("physics2d_phase_gate"),
                vec!["forces_worlds::force_buffer_impulse_produces_analytical_delta_v"],
                25,
            )
            .with_passed_inventory_digest(
                "74fec9ebe68a09c15abfb8db7545fee450a60a5b6f0796d589cad9601dcee7da",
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
        vec!["test", "-p", "acacia-node", "--no-default-features"],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            LibtestSuite::new(
                "acacia-node",
                CargoTestTarget::Lib,
                vec!["canonicalize::tests::canonicalize_rewrites_names_to_descriptor_ids"],
                114,
            )
            .with_passed_inventory_digest(
                "b773cc9215fde59cfc3e405549bf68eef5d695b90540f946f4a89ec838c4332d",
            ),
            LibtestSuite::new(
                "acacia-node",
                CargoTestTarget::IntegrationTest("dimension_boundary"),
                vec![
                    "packed_2d_dimension_is_a_hard_error_when_2d_is_disabled",
                    "packed_3d_dimension_is_a_hard_error_when_3d_is_disabled",
                ],
                2,
            ),
            doc_tests_suite("acacia-node", "acacia_node"),
        ],
    )
    .with_timeout(Duration::from_secs(180))
}

fn empty_libtest_suite(package: &'static str, target: CargoTestTarget) -> LibtestSuite {
    LibtestSuite::new(package, target, Vec::new(), 0)
}

fn doc_tests_suite(package: &'static str, crate_name: &'static str) -> LibtestSuite {
    empty_libtest_suite(package, CargoTestTarget::DocTests(crate_name))
}

fn library_and_docs_suites(
    package: &'static str,
    crate_name: &'static str,
    required_tests: Vec<&'static str>,
    expected_executed: usize,
    passed_inventory_digest: &'static str,
) -> Vec<LibtestSuite> {
    vec![
        LibtestSuite::new(
            package,
            CargoTestTarget::Lib,
            required_tests,
            expected_executed,
        )
        .with_passed_inventory_digest(passed_inventory_digest),
        doc_tests_suite(package, crate_name),
    ]
}

fn editor_filtered_suites(
    required_tests: Vec<&'static str>,
    expected_executed: usize,
) -> Vec<LibtestSuite> {
    vec![
        LibtestSuite::new(
            "acacia-editor",
            CargoTestTarget::Lib,
            required_tests,
            expected_executed,
        ),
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

fn tilemap_filtered_lib_suite(
    required_tests: Vec<&'static str>,
    expected_executed: usize,
    passed_inventory_digest: Option<&'static str>,
) -> Vec<LibtestSuite> {
    let mut library = LibtestSuite::new(
        "acacia-tilemap",
        CargoTestTarget::Lib,
        required_tests,
        expected_executed,
    );
    if let Some(digest) = passed_inventory_digest {
        library = library.with_passed_inventory_digest(digest);
    }
    vec![library]
}

fn dev_filtered_bin_suites(required_test: &'static str) -> Vec<LibtestSuite> {
    vec![
        LibtestSuite::new(
            "acacia-dev",
            CargoTestTarget::Bin("acacia-dev"),
            vec![required_test],
            1,
        ),
        empty_libtest_suite(
            "acacia-dev",
            CargoTestTarget::IntegrationTest("backend_conformance"),
        ),
        empty_libtest_suite(
            "acacia-dev",
            CargoTestTarget::IntegrationTest("dependency_contract"),
        ),
    ]
}
