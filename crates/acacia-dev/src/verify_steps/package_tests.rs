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
                    "editor_host_is_frontend_neutral",
                    "editor_mcp_tests_request_only_the_fixture_editor_feature",
                    "runtime_facing_crates_exclude_the_editor",
                ],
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
            LibtestOutcome::new(required.clone())
                .with_expected_ignored(ignored.clone()),
            LibtestOutcome::new(required)
                .with_expected_ignored(ignored),
        ),
    )
}

fn backend_conformance_suite() -> LibtestSuite {
    LibtestSuite::for_hosts(
        "acacia-dev",
        CargoTestTarget::IntegrationTest("backend_conformance"),
        HostExpectations::new(
            LibtestOutcome::new(Vec::new()),
            LibtestOutcome::new(Vec::new()).with_expected_ignored(vec!["backend_conformance"]),
            LibtestOutcome::new(Vec::new()),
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
                vec!["import_model::tests::stage_external_model_rejects_unsupported_extension"]
            )
            ,
            LibtestSuite::for_hosts(
                "acacia-import-cli",
                CargoTestTarget::IntegrationTest("import_model"),
                HostExpectations::new(
                    LibtestOutcome::new(vec!["rejects_unsupported_extension"])
                        ,
                    LibtestOutcome::new(vec!["rejects_unsupported_extension"])
                        ,
                    LibtestOutcome::new(vec!["rejects_unsupported_extension"]),
                ),
            ),
            doc_tests_suite("acacia-import-cli", "acacia_import_cli"),
        ],
    )
    // Queues on cargo's artifact-directory lock behind concurrent steps.
    .with_timeout(Duration::from_secs(900))
}

fn editor_lib_suite() -> LibtestSuite {
    let common = vec![
        "dock::model::tests::center_drop_onto_own_solo_leaf_is_noop",
        "dock::model::tests::close_panel_collapses_emptied_leaf_and_its_parent",
        "dock::model::tests::drop_zone_classifies_center_and_edges",
        "dock::model::tests::edge_split_into_same_orientation_parent_inserts_sibling",
        "dock::model::tests::empty_tree_normalizes_to_single_empty_leaf",
        "dock::model::tests::find_panel_returns_path_and_tab_index",
        "dock::model::tests::insert_panel_at_root_edge_recreates_side_region",
        "dock::model::tests::is_selected_reflects_leaf_selected_tab",
        "dock::model::tests::mounted_panels_lists_every_tab_in_order",
        "dock::model::tests::move_panel_center_appends_a_tab_and_detaches_old_home",
        "dock::model::tests::move_panel_edge_splits_the_target_leaf",
        "dock::model::tests::move_panel_to_index_clamps_an_out_of_range_index_to_the_end",
        "dock::model::tests::move_panel_to_index_inserts_at_the_requested_slot_not_the_end",
        "dock::model::tests::move_panel_to_index_is_a_noop_when_the_target_path_is_not_a_leaf",
        "dock::model::tests::normalize_flattens_nested_same_orientation_splits",
        "dock::model::tests::normalize_keeps_cross_orientation_nesting",
        "dock::model::tests::panel_stays_mounted_in_exactly_one_leaf_after_moves",
        "dock::model::tests::select_panel_selects_the_tab_containing_that_panel",
        "dock::model::tests::select_tab_updates_selection_within_bounds",
        "dock::model::tests::set_split_boundary_positions_the_boundary_and_conserves_total",
        "dock::model::tests::set_split_boundary_respects_min_fraction",
        "dock::model::tests::set_split_boundary_uses_side_specific_minimums",
        "dock::model::tests::set_split_boundary_works_on_a_middle_gutter",
        "dock::model::tests::tree_round_trips_through_toml",
        "dock::persist::tests::load_missing_file_returns_none",
        "dock::persist::tests::load_rejects_duplicate_docked_panels",
        "dock::persist::tests::load_rejects_layouts_that_mix_panel_homes",
        "dock::persist::tests::load_rejects_missing_builtin_panels",
        "dock::persist::tests::load_rejects_missing_floating_field",
        "dock::persist::tests::load_rejects_panel_that_is_docked_and_floating",
        "dock::persist::tests::load_rejects_panels_disabled_by_current_packages",
        "dock::persist::tests::load_rejects_unknown_floating_panels",
        "dock::persist::tests::load_rejects_unknown_panels",
        "dock::persist::tests::load_requires_schema_v1",
        "dock::persist::tests::save_then_load_round_trips_the_default_tree",
        "dock::persist::tests::save_then_load_round_trips_the_floating_set",
        "dock::registry::tests::debugger_and_profiler_are_editor_owned_panels",
        "dock::registry::tests::default_tree_is_already_normalized",
        "dock::registry::tests::default_tree_keeps_timeline_bottom_and_inspector_right",
        "dock::registry::tests::default_tree_mounts_every_registered_panel",
        "dock::registry::tests::default_tree_stacks_authoring_structure_tabs_on_the_left",
        "dock::registry::tests::descriptor_lookup_and_titles",
        "dock::registry::tests::graph_is_a_package_owned_render_panel",
        "dock::registry::tests::graph_panel_availability_follows_the_graph_package",
        "dock::registry::tests::package_aware_default_tree_mounts_only_available_panels",
        "dock::registry::tests::render_panels_are_unavailable_without_render_package",
        "dock::solve::tests::horizontal_split_divides_width_minus_gutter",
        "dock::solve::tests::leaves_do_not_overlap_and_tile_the_axis",
        "dock::solve::tests::paths_resolve_back_to_the_right_panels",
        "dock::solve::tests::single_leaf_fills_the_area",
        "dock::solve::tests::weights_drive_proportional_sizes",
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
            LibtestOutcome::new(unix.clone()).with_expected_ignored(ignored.clone()),
            LibtestOutcome::new(unix).with_expected_ignored(ignored),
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
            "import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d",
            "--",
            "--test-threads=1",
        ],
        LibtestSelection::new(None, false, false).with_package_wide(true),
        vec![
            editor_lib_suite(),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("control_parity"),
                vec!["direct_host_and_ndjson_session_have_world_authoring_parity"]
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
                ]
            )
            .unix_only(),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("hud_corpus_round_trip"),
                vec!["hud_corpus_round_trip"]
            )
            .unix_only(),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("ux_snapshots"),
                vec!["routes::route_schema_and_session_replay_ux_contract_snapshot"]
            )
            .unix_only(),
            LibtestSuite::new(
                "acacia-editor",
                CargoTestTarget::IntegrationTest("workflows"),
                vec!["headless_world::headless_host_world_asset_and_console_routes_workflow"]
            )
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
                ]
            )
            ,
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("input_injection"),
                vec![]
            )
            .with_expected_ignored(vec![
                "injected_keys_reach_a_script_via_the_keyboard_api",
            ]),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("mixed_scripted_play"),
                vec![]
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
                ]
            ),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("render_frame"),
                vec![]
            )
            .with_expected_ignored(vec![
                "render_camera_clear_to_image",
                "render_cube_geometry_to_image",
                "render_ui_canvas_overlay_to_image",
            ]),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("runtime_api_probe"),
                vec![]
            )
            .with_expected_ignored(vec![
                "runtime_window_input_and_asset_server_apis",
            ]),
            LibtestSuite::new(
                "acacia-editor-runtime",
                CargoTestTarget::IntegrationTest("scripted_play"),
                vec![]
            )
            .with_expected_ignored(vec![
                "coreclr_script_executes_and_mutates_transform",
            ]),
            doc_tests_suite("acacia-editor-runtime", "acacia_editor_runtime"),
        ],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    // Play-mode tests build their graphics from the adapter env, so the step
    // names the class the fleet provides; these tests measure real hardware on
    // every host rather than llvmpipe on some of them.
    .with_env("ACACIA_GPU_TEST_ADAPTER", host_gpu_adapter_class())
    // Concurrent steps share one target directory; the budget covers
    // queueing on cargo's artifact-directory lock, not the tests.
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
    // These assertions moved out of the shell viewport_render integration
    // test, which required only a unix desktop. They cover world and
    // draw-entry construction rather than pixels, so the suite passes even
    // where the Vulkan driver cannot open a render node.
    .requiring_host(HostPlatform::UnixDesktop)
    .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
    .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
    .with_env("RUST_TEST_THREADS", "1")
    .with_timeout(Duration::from_secs(600))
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
                vec!["system_tests::step::gravity_moves_dynamic_body_down"]
            )
            ,
            LibtestSuite::new(
                "acacia-physics3d-rapier",
                CargoTestTarget::IntegrationTest("ffi_rigidbody"),
                vec!["center_of_mass_reads_live_physics_body"]
            )
            ,
            LibtestSuite::new(
                "acacia-physics3d-rapier",
                CargoTestTarget::IntegrationTest("physics_phase_gate"),
                vec!["app_queries::compound_collider_via_app"]
            )
            ,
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
                vec!["plugin::tests::gravity_pulls_dynamic_body_down"]
            )
            ,
            LibtestSuite::new(
                "acacia-physics2d-rapier",
                CargoTestTarget::IntegrationTest("ffi_gravity"),
                vec!["gravity_get_set_default_world"]
            )
            ,
            LibtestSuite::new(
                "acacia-physics2d-rapier",
                CargoTestTarget::IntegrationTest("physics2d_phase_gate"),
                vec!["forces_worlds::force_buffer_impulse_produces_analytical_delta_v"]
            )
            ,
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
                vec!["canonicalize::tests::canonicalize_rewrites_names_to_descriptor_ids"]
            )
            ,
            LibtestSuite::new(
                "acacia-node",
                CargoTestTarget::IntegrationTest("dimension_boundary"),
                vec![
                    "packed_2d_dimension_is_a_hard_error_when_2d_is_disabled",
                    "packed_3d_dimension_is_a_hard_error_when_3d_is_disabled",
                ]
            ),
            doc_tests_suite("acacia-node", "acacia_node"),
        ],
    )
    .with_timeout(Duration::from_secs(180))
}

fn empty_libtest_suite(package: &'static str, target: CargoTestTarget) -> LibtestSuite {
    LibtestSuite::new(package, target, Vec::new())
}

fn doc_tests_suite(package: &'static str, crate_name: &'static str) -> LibtestSuite {
    empty_libtest_suite(package, CargoTestTarget::DocTests(crate_name))
}

fn library_and_docs_suites(
    package: &'static str,
    crate_name: &'static str,
    required_tests: Vec<&'static str>,
) -> Vec<LibtestSuite> {
    vec![
        LibtestSuite::new(package, CargoTestTarget::Lib, required_tests),
        doc_tests_suite(package, crate_name),
    ]
}

fn editor_filtered_suites(required_tests: Vec<&'static str>) -> Vec<LibtestSuite> {
    vec![
        LibtestSuite::new("acacia-editor", CargoTestTarget::Lib, required_tests),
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

fn tilemap_filtered_lib_suite(required_tests: Vec<&'static str>) -> Vec<LibtestSuite> {
    vec![LibtestSuite::new(
        "acacia-tilemap",
        CargoTestTarget::Lib,
        required_tests,
    )]
}

fn dev_filtered_bin_suites(required_test: &'static str) -> Vec<LibtestSuite> {
    vec![
        LibtestSuite::new(
            "acacia-dev",
            CargoTestTarget::Bin("acacia-dev"),
            vec![required_test]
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
