struct GpuGateExpectation {
    id: &'static str,
    target: CargoTestTarget,
    required_tests: &'static [&'static str],
}

const NEW_GPU_GATE_EXPECTATIONS: &[GpuGateExpectation] = &[
    GpuGateExpectation {
        id: "gpu.phase-gate",
        target: CargoTestTarget::IntegrationTest("gpu_phase_gate"),
        required_tests: &[
            "gpu_device_new_returns_result_without_panicking",
            "headless_buffer_write_and_readback_roundtrip",
            "mapped_staging_buffer_reads_without_a_second_copy",
            "mapped_staging_buffer_uses_the_latest_submission_when_unspecified",
            "stale_handle_returns_invalid_handle_error",
            "texture_pool_reuses_released_textures",
            "offscreen_clear_roundtrips_through_acacia_commands",
            "texture_recreate_and_adapter_snapshot_use_backend_neutral_data",
        ],
    },
    GpuGateExpectation {
        id: "gpu.stress",
        target: CargoTestTarget::IntegrationTest("gpu_stress"),
        required_tests: &[
            "buffer_store_churn_never_revalidates_stale_handles",
            "texture_pool_thrash_reuses_one_allocation_set",
            "buffer_pool_thrash_and_eviction_keep_live_handles_valid",
            "ordered_packet_burst_keeps_explicit_submission_order",
        ],
    },
    GpuGateExpectation {
        id: "gpu.render-allocator",
        target: CargoTestTarget::Lib,
        required_tests: &[
            "allocator::tests::viewport_relative_allocation",
            "allocator::tests::half_scale_allocation",
            "allocator::tests::fixed_size_allocation",
            "allocator::tests::camera_resources_allocate_msaa_attachments_and_single_sampled_resolves",
            "allocator::tests::post_resources_stay_single_sampled_when_graph_uses_msaa",
            "allocator::tests::buffer_allocation",
            "allocator::tests::buffer_allocation_reuses_buffer_pool",
            "allocator::tests::imported_passthrough",
            "allocator::tests::release_returns_to_pool",
            "allocator::tests::usage_flag_accumulation",
        ],
    },
    GpuGateExpectation {
        id: "gpu.render-execute",
        target: CargoTestTarget::Lib,
        required_tests: &[
            "execute::tests::minimal_clear_pass_executes",
            "execute::tests::compute_pass_executes",
            "execute::tests::msaa_color_pass_resolves_for_later_single_sample_pass",
            "execute::tests::two_pass_chain_executes_in_order",
            "execute::tests::overdraw_uses_load_not_clear",
            "execute::tests::orphan_pass_callback_never_invoked",
        ],
    },
    GpuGateExpectation {
        id: "gpu.render-phase-gate",
        target: CargoTestTarget::IntegrationTest("render_graph_phase_gate"),
        required_tests: &[
            "gpu_minimal_clear_pass",
            "gpu_two_pass_pipeline",
            "gpu_pixel_readback_proves_clear",
            "gpu_orphan_pass_callback_dropped_not_invoked",
            "missing_mesh_no_crash",
            "invalid_shader_no_crash",
            "zero_index_mesh_skip",
        ],
    },
    GpuGateExpectation {
        id: "gpu.vfx-buffer-pool",
        target: CargoTestTarget::Lib,
        required_tests: &[
            "gpu::buffers::tests::pool_reuse_returns_same_handle_no_realloc",
            "gpu::buffers::tests::pool_distinct_keys_do_not_alias",
            "gpu::buffers::tests::pool_cool_reclaim_after_idle_frames",
            "gpu::buffers::tests::buffer_set_byte_size_matches_components",
            "gpu::buffers::tests::ping_pong_swaps_read_write",
        ],
    },
    GpuGateExpectation {
        id: "gpu.cloth-mesh-output",
        target: CargoTestTarget::Lib,
        required_tests: &[
            "mesh_output::tests::gpu_upload_creates_vertex_buffer_and_clears_dirty",
            "mesh_output::tests::gpu_store_cleanup_destroys_stale_buffer",
        ],
    },
    GpuGateExpectation {
        id: "gpu.shader-variant-cache",
        target: CargoTestTarget::Lib,
        required_tests: &[
            "variant_cache::tests::cache_reuses_baked_module_and_clear_releases_it",
            "variant_cache::tests::different_baked_variants_create_different_modules",
        ],
    },
    GpuGateExpectation {
        id: "gpu.tilemap-frame-upload",
        target: CargoTestTarget::Lib,
        required_tests: &[
            "gpu_frame::tests::shared_view_layout_clone_preserves_pipeline_identity",
            "gpu_frame::tests::upload_buffer_reuses_capacity_and_skips_unchanged_payloads",
        ],
    },
    GpuGateExpectation {
        id: "gpu.downlevel-storage-buffer-contract",
        target: CargoTestTarget::IntegrationTest("downlevel_storage_buffers"),
        required_tests: &[
            "four_storage_buffer_limit_accepts_every_shaped_pipeline_and_rejects_five",
        ],
    },
    GpuGateExpectation {
        id: "gpu.ordered-backend-recording",
        target: CargoTestTarget::IntegrationTest("ordered_backend_recording"),
        required_tests: &["linked_backend_preserves_concurrently_recorded_packet_order"],
    },
    GpuGateExpectation {
        id: "gpu.acacia-gpu-library",
        target: CargoTestTarget::Lib,
        required_tests: &[
            "bind_group_store::tests::create_bind_group_with_buffer",
            "bind_group_store::tests::invalid_buffer_handle_returns_error",
            "buffer_pool::tests::acquire_creates_buffer",
            "buffer_pool::tests::different_sizes_separate_pools",
            "buffer_pool::tests::different_usages_separate_pools",
            "buffer_pool::tests::eviction_destroys_stale",
            "buffer_pool::tests::in_use_not_evicted",
            "buffer_pool::tests::release_returns_to_pool",
            "buffer_pool::tests::reuse_released_buffer",
            "buffer_store::tests::create_buffer",
            "buffer_store::tests::create_init_and_write",
            "buffer_store::tests::destroy_and_stale_handle",
            "compute_buffer::tests::dirty_gpu_upload_handles_unaligned_size",
            "compute_buffer::tests::sync_gpu_to_cpu_handles_unaligned_size",
            "compute_buffer::tests::sync_gpu_to_cpu_preserves_dirty_cpu_data",
            "compute_buffer::tests::sync_gpu_to_cpu_without_gpu_buffer_is_noop",
            "compute_shader::tests::load_package_rejects_corrupted_backend_artifact",
            "plugin::tests::compute_plugin_installs_compute_and_readback_resources",
            "plugin::tests::evict_system_runs_without_panic",
            "plugin::tests::plugin_inserts_only_rendering_resources",
            "plugin::tests::plugin_preserves_an_injected_device_and_stores",
            "plugin::tests::try_build_reports_failure_or_inserts_resources",
            "render_texture::tests::create_with_gpu_allocates_and_destroy_releases_texture",
            "render_texture::tests::multisampled_render_texture_omits_the_copy_usages",
            "runtime_texture::tests::cpu_destroy_rejects_gpu_backed_texture",
            "sampler_cache::tests::different_desc_different_handle",
            "sampler_cache::tests::sampler_dedup",
            "texture_pool::tests::acquire_creates_texture",
            "texture_pool::tests::different_formats_separate_pools",
            "texture_pool::tests::different_usage_flags_separate_pools",
            "texture_pool::tests::eviction_destroys_stale",
            "texture_pool::tests::in_use_not_evicted",
            "texture_pool::tests::release_returns_to_pool",
            "texture_pool::tests::reuse_released_texture",
            "texture_store::tests::create_texture_and_view",
            "texture_store::tests::destroy_texture_stale_handle",
            "texture_store::tests::release_keeps_external_texture_clones_alive",
            "texture_store::tests::write_mip_rejects_out_of_range_level",
        ],
    },
    GpuGateExpectation {
        id: "gpu.animation-morph-target",
        target: CargoTestTarget::Lib,
        required_tests: &[
            "systems::tests::static_morph_override_replaces_and_destroys_previous_gpu_buffer",
        ],
    },
    GpuGateExpectation {
        id: "gpu.material-light-upload",
        target: CargoTestTarget::Lib,
        required_tests: &[
            "lit_plugin::tests::prepare_lights_concentrates_spot_power_as_cone_narrows",
            "lit_plugin::tests::prepare_lights_preserves_directional_illuminance",
            "lit_plugin::tests::prepare_lights_uploads_point_lumens_as_candela",
        ],
    },
    GpuGateExpectation {
        id: "gpu.material-lod-mesh",
        target: CargoTestTarget::Lib,
        required_tests: &[
            "systems::tests::resolve_lod_gpu_mesh_swaps_to_selected_lod_with_fallbacks",
        ],
    },
    GpuGateExpectation {
        id: "gpu.material-unlit-vertex-override",
        target: CargoTestTarget::Lib,
        required_tests: &[
            "gpu_driven_unlit::live::tests::vertex_overridden_entity_stays_on_legacy_unlit_path",
        ],
    },
    GpuGateExpectation {
        id: "gpu.light2d-plugin",
        target: CargoTestTarget::IntegrationTest("plugin"),
        required_tests: &["light2d_plugin_bootstraps_gpu_resources_when_device_present"],
    },
    GpuGateExpectation {
        id: "gpu.shell-model-thumbnails",
        target: CargoTestTarget::Bin("acacia-editor-shell"),
        required_tests: &[
            "app::background_work::model_thumbnails::tests::gpu_tests::framed_fragment_instance_thumbnail_renders_non_blank",
            "app::background_work::model_thumbnails::tests::gpu_tests::framed_model_thumbnail_renders_non_blank",
        ],
    },
    GpuGateExpectation {
        id: "gpu.scripting-ffi-readback",
        target: CargoTestTarget::Lib,
        required_tests: &[
            "ffi::compute::tests::readback_ffi_gpu_path_roundtrips_unaligned_buffer",
        ],
    },
];

fn required_gpu_target(step: &Step) -> &LibtestTarget {
    let EvidencePolicy::RequiredCapability(required) = &step.evidence_policy else {
        panic!(
            "{} must require an explicit GPU capability",
            step.id.as_str()
        );
    };
    assert_eq!(
        required.capability,
        RequiredCapabilityKind::GpuAdapter,
        "{}",
        step.id.as_str()
    );
    let EvidencePolicy::LibtestTarget(target) = required.oracle.as_ref() else {
        panic!("{} must qualify libtest output", step.id.as_str());
    };
    target
}

fn modeled_gpu_outcome(suite: &LibtestSuite) -> &LibtestOutcome {
    suite
        .current_outcome()
        .or(suite.expectations.macos_aarch64.as_ref())
        .or(suite.expectations.linux_x86_64.as_ref())
        .or(suite.expectations.windows_x86_64.as_ref())
        .expect("GPU suite must model at least one host")
}

fn new_gpu_gate_steps() -> Vec<Step> {
    let mut steps = gpu_suite_steps();
    steps.extend(gpu_inventory_steps());
    steps
}

#[test]
fn gpu_gate_groups_have_stable_machine_identities() {
    let suite_ids = gpu_suite_steps()
        .iter()
        .map(|step| step.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        suite_ids,
        vec![
            "gpu.phase-gate",
            "gpu.stress",
            "gpu.render-allocator",
            "gpu.render-execute",
            "gpu.render-phase-gate",
            "gpu.vfx-buffer-pool",
            "gpu.cloth-mesh-output",
            "gpu.shader-variant-cache",
            "gpu.tilemap-frame-upload",
            "gpu.downlevel-storage-buffer-contract",
        ]
    );
    let inventory_ids = gpu_inventory_steps()
        .iter()
        .map(|step| step.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        inventory_ids,
        vec![
            "gpu.ordered-backend-recording",
            "gpu.acacia-gpu-library",
            "gpu.animation-morph-target",
            "gpu.material-light-upload",
            "gpu.material-lod-mesh",
            "gpu.material-unlit-vertex-override",
            "gpu.light2d-plugin",
            "gpu.shell-model-thumbnails",
            "gpu.scripting-ffi-readback",
        ]
    );
}

#[test]
fn every_gpu_step_is_required_parallel_uncached_and_target_bound() {
    for step in gpu_steps().into_iter().filter(is_gpu_gate) {
        let target = required_gpu_target(&step);
        assert!(
            step.env.contains(&("ACACIA_REQUIRE_GPU", "1")),
            "{} can silently skip without required-GPU mode",
            step.id.as_str()
        );
        assert!(
            step.env
                .contains(&("ACACIA_GPU_TEST_ADAPTER", "hardware")),
            "{} does not require a hardware adapter",
            step.id.as_str()
        );
        assert!(
            !step.env.iter().any(|(key, _)| *key == "RUST_TEST_THREADS"),
            "{} caps libtest worker concurrency",
            step.id.as_str()
        );
        assert!(
            !step.args.contains(&"--test-threads=1"),
            "{} serializes its libtest target",
            step.id.as_str()
        );
        assert!(
            step.scheduling_resources().contains(&StepResource::Gpu),
            "{} can run beside another step on the same adapter",
            step.id.as_str()
        );
        assert!(
            step.no_cache,
            "{} must not cache GPU evidence",
            step.id.as_str()
        );
        assert_eq!(
            target.required_suites.len(),
            1,
            "{} must bind one Cargo target",
            step.id.as_str()
        );
        let suite = &target.required_suites[0];
        assert_eq!(target.packages, vec![suite.package], "{}", step.id.as_str());
        assert_ne!(
            suite.target,
            CargoTestTarget::Default,
            "{} has an inexact Cargo target",
            step.id.as_str()
        );
        let outcome = modeled_gpu_outcome(suite);
        assert!(
            !outcome.required_tests.is_empty(),
            "{} names no required test identity",
            step.id.as_str()
        );
    }
}

#[test]
fn software_tier_reuses_the_gpu_catalog_with_a_strict_adapter_policy() {
    let hardware = gpu_steps();
    let software = gpu_software_steps();
    assert_eq!(hardware.len(), software.len());

    for (hardware, software) in hardware.iter().zip(&software) {
        let mut expected = hardware.clone();
        if !is_gpu_gate(hardware) {
            assert_eq!(&expected, software, "{}", hardware.id.as_str());
            continue;
        }
        expected
            .env
            .iter_mut()
            .find(|(key, _)| *key == "ACACIA_GPU_TEST_ADAPTER")
            .unwrap()
            .1 = "software";
        expected.env.push(("LP_NUM_THREADS", "0"));
        assert_eq!(&expected, software, "{}", hardware.id.as_str());
    }
    assert_eq!(VerifyTier::GpuSoftware.steps(), software);
}

#[test]
fn linux_tier_runs_the_gpu_catalog_on_a_software_adapter() {
    let linux = linux_steps();
    for step in gpu_software_steps() {
        assert!(
            linux.contains(&step),
            "linux steps must include the software GPU step {}",
            step.id.as_str()
        );
    }
    assert!(
        linux
            .iter()
            .filter(|step| step.id.as_str().starts_with("gpu."))
            .all(|step| {
                !step
                    .env
                    .contains(&("ACACIA_GPU_TEST_ADAPTER", "hardware"))
            }),
        "linux GPU steps must not require a hardware adapter"
    );
}

#[test]
fn mac_and_all_tiers_run_the_gpu_catalog_on_a_hardware_adapter() {
    let hardware = gpu_steps();
    for (tier, steps) in [("mac", mac_steps()), ("all", all_steps())] {
        for step in &hardware {
            assert!(
                steps.contains(step),
                "{tier} steps must include the hardware GPU step {}",
                step.id.as_str()
            );
        }
        assert!(
            steps
                .iter()
                .filter(|step| step.id.as_str().starts_with("gpu."))
                .all(|step| {
                    !step
                        .env
                        .contains(&("ACACIA_GPU_TEST_ADAPTER", "software"))
                }),
            "{tier} GPU steps must not require a software adapter"
        );
    }
}

#[test]
fn no_step_outside_the_gpu_catalog_requests_a_software_adapter() {
    for (tier, steps) in [
        ("mac", mac_steps()),
        ("linux", linux_steps()),
        ("all", all_steps()),
    ] {
        for step in steps
            .iter()
            .filter(|step| !step.id.as_str().starts_with("gpu."))
        {
            assert!(
                !step
                    .env
                    .contains(&("ACACIA_GPU_TEST_ADAPTER", "software")),
                "{tier} step {} requests a software adapter outside the GPU catalog",
                step.id.as_str()
            );
        }
    }
}

#[test]
fn new_gpu_gates_pin_exact_targets_and_test_identities() {
    let steps = new_gpu_gate_steps();
    assert_eq!(steps.len(), NEW_GPU_GATE_EXPECTATIONS.len());
    for expected in NEW_GPU_GATE_EXPECTATIONS {
        let step = steps
            .iter()
            .find(|step| step.id.as_str() == expected.id)
            .unwrap_or_else(|| panic!("missing required GPU gate {}", expected.id));
        let target = required_gpu_target(step);
        let suite = &target.required_suites[0];
        let outcome = modeled_gpu_outcome(suite);
        assert_eq!(suite.target, expected.target, "{}", expected.id);
        assert_eq!(
            outcome.required_tests, expected.required_tests,
            "{}",
            expected.id
        );
        assert!(
            step.configuration_error().is_none(),
            "{} has an invalid exact-evidence command: {:?}",
            expected.id,
            step.evidence_policy
        );
    }
}

#[test]
fn tilemap_gpu_gate_uses_the_owning_module_filter() {
    let step = gpu_suite_steps()
        .into_iter()
        .find(|step| step.id.as_str() == "gpu.tilemap-frame-upload")
        .expect("GPU tier must execute the tilemap upload suite");
    let target = required_gpu_target(&step);
    assert_eq!(target.selection.filter, Some("gpu_frame::tests::"));
    assert!(!step.args.contains(&"frame_prep"));
    assert!(!step.args.contains(&"visible_range"));
}

#[test]
fn shell_model_thumbnail_gate_selects_its_complete_package_closure() {
    let step = gpu_inventory_steps()
        .into_iter()
        .find(|step| step.id.as_str() == "gpu.shell-model-thumbnails")
        .expect("GPU tier must execute the editor shell model-thumbnail contracts");
    let feature_index = step
        .args
        .iter()
        .position(|argument| *argument == "--features")
        .expect("model-thumbnail gate must select its editor package features");
    assert_eq!(
        step.args[feature_index + 1],
        "editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-tilemap,editor-package-acacia-timeline,editor-package-acacia-ui,editor-package-acacia-video"
    );
}
