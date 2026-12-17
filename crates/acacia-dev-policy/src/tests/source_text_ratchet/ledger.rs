// Source-text tests that predate the ratchet. Entries are exact call-site
// identities, not a total. Remove retired inspections from this ledger;
// renaming, replacement, or addition fails. Keep sorted by path and test name.
pub(super) const LEGACY_SOURCE_TEXT_TESTS: &[(&str, &str)] = &[
    (
        "crates/acacia-boot/src/tests/ffi.rs",
        "tests::ffi::header_names_every_exported_symbol",
    ),
    (
        "crates/acacia-cli/src/tests/lib/mod.rs",
        "tests::build_validation_is_owned_by_build_crate",
    ),
    (
        "crates/acacia-cli/src/tests/lib/mod.rs",
        "tests::default_features_expose_project_commands",
    ),
    (
        "crates/acacia-cli/src/tests/lib/mod.rs",
        "tests::full_feature_exposes_every_optional_command_family",
    ),
    (
        "crates/acacia-editor/src/tests/project/assets_a.rs",
        "project::tests::player_build_spawns_the_resolved_cli_not_the_running_exe",
    ),
    (
        "crates/acacia-editor/src/tests/project/assets_b.rs",
        "project::tests::project_caches_authoritative_reference_editor_metadata_and_refreshes_it_on_open_and_build",
    ),
    (
        "crates/acacia-editor/src/tests/session/architecture.rs",
        "session::tests::architecture::editor_host_is_a_stateless_route_adapter",
    ),
    (
        "crates/acacia-editor/src/tests/session/architecture.rs",
        "session::tests::architecture::session_tree_is_wire_free_and_uniquely_owns_play_state",
    ),
    (
        "crates/acacia-graph-view-ui/tests/integration/main.rs",
        "integration::main::ui_projection_manifest_excludes_authoring_encoder_and_scripting_crates",
    ),
    (
        "crates/acacia-graph-view/tests/integration/main.rs",
        "integration::main::runtime_public_surface_has_no_source_topology_mutation_or_encoding_api",
    ),
    (
        "crates/acacia-graph-view/tests/integration/main.rs",
        "integration::main::runtime_view_manifest_excludes_authoring_and_encoder_crates",
    ),
    (
        "crates/acacia-graph/src/tests/boundary_tests/mod.rs",
        "boundary_tests::authoring_core_has_no_runtime_editor_or_import_dependency",
    ),
    (
        "crates/acacia-graph/tests/integration/dependency_boundary.rs",
        "integration::main::dependency_boundary::player_and_managed_surfaces_do_not_depend_on_graph_authoring",
    ),
    (
        "crates/acacia-runtime/src/tests/render2d.rs",
        "tests::render2d::windows_runtime_uses_gnu_export_all_for_the_complete_ffi_surface",
    ),
    (
        "crates/acacia-runtime/src/tests/source_layout.rs",
        "tests::source_layout::web_boot_data_and_fetch_are_split_from_web_entrypoint",
    ),
    (
        "crates/acacia-runtime/src/tests/source_layout.rs",
        "tests::source_layout::web_boot_reconciles_lifecycle_after_startup_script_attachment",
    ),
    (
        "crates/acacia-runtime/src/tests/source_layout.rs",
        "tests::source_layout::web_managed_dispatch_is_split_from_web_boot",
    ),
    (
        "crates/acacia-shader/src/tests/graph_compiler/mod.rs",
        "graph_compiler::tests::emits_naga_valid_unlit_and_pbr_outputs",
    ),
    (
        "crates/acacia-shader/src/tests/graph_compiler/mod.rs",
        "graph_compiler::tests::lowering_is_stable_across_ir_declaration_order",
    ),
    (
        "crates/acacia-shader/tests/integration/graph_feature_boundary.rs",
        "integration::main::graph_feature_boundary::graph_authoring_dependency_and_modules_remain_explicitly_gated",
    ),
    (
        "crates/acacia-ui-core/src/tests/boundary_tests/mod.rs",
        "boundary_tests::manifest_has_no_render_window_input_or_gpu_runtime_dependencies",
    ),
];

pub(super) fn assert_no_stale_entries(actual: &[(String, String)]) {
    let stale: Vec<_> = LEGACY_SOURCE_TEXT_TESTS
        .iter()
        .filter(|(path, test)| {
            !actual
                .iter()
                .any(|(actual_path, actual_test)| actual_path == path && actual_test == test)
        })
        .collect();
    assert!(stale.is_empty(), "remove retired source-text allowances: {stale:#?}");
}
