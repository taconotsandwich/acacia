const INSTANCE_UPLOAD_DEDUP_PROBE: &str =
    "instance_gpu_buffer::tests::unchanged_instances_do_not_queue_another_upload";
const UNLIT_VERTEX_OVERRIDE_PROBE: &str =
    "gpu_driven_unlit::live::tests::vertex_overridden_entity_stays_on_legacy_unlit_path";

fn required_gpu_step(
    id: &'static str,
    name: &'static str,
    args: Vec<&'static str>,
    selection: LibtestSelection,
    suite: LibtestSuite,
    timeout_secs: u64,
) -> Step {
    required_libtest_step(
        id,
        name,
        args,
        RequiredCapabilityKind::GpuAdapter,
        selection,
        vec![suite],
    )
    .with_timeout(Duration::from_secs(timeout_secs))
    .no_cache()
}

pub(crate) fn gpu_suite_steps() -> Vec<Step> {
    vec![
        required_gpu_step(
            "gpu.phase-gate",
            "GPU phase-gate integration tests",
            vec!["test", "-p", "acacia-gpu", "--test", "gpu_phase_gate", "--"],
            LibtestSelection::new(None, false, false),
            LibtestSuite::new(
                "acacia-gpu",
                CargoTestTarget::IntegrationTest("gpu_phase_gate"),
            ),
            300,
        ),
        required_gpu_step(
            "gpu.stress",
            "GPU resource stress tests",
            vec!["test", "-p", "acacia-gpu", "--test", "gpu_stress", "--"],
            LibtestSelection::new(None, false, false),
            LibtestSuite::new("acacia-gpu", CargoTestTarget::IntegrationTest("gpu_stress")),
            600,
        ),
        required_gpu_step(
            "gpu.render-allocator",
            "render GPU allocation tests",
            vec![
                "test",
                "-p",
                "acacia-render",
                "--lib",
                "allocator::tests::",
                "--",
            ],
            LibtestSelection::new(Some("allocator::tests::"), false, false),
            LibtestSuite::new("acacia-render", CargoTestTarget::Lib),
            600,
        ),
        required_gpu_step(
            "gpu.render-execute",
            "render graph GPU execution tests",
            vec![
                "test",
                "-p",
                "acacia-render",
                "--lib",
                "execute::tests::",
                "--",
            ],
            LibtestSelection::new(Some("execute::tests::"), false, false),
            LibtestSuite::new("acacia-render", CargoTestTarget::Lib),
            600,
        ),
        required_gpu_step(
            "gpu.render-phase-gate",
            "render graph GPU phase-gate tests",
            vec![
                "test",
                "-p",
                "acacia-render",
                "--test",
                "render_graph_phase_gate",
                "--",
            ],
            LibtestSelection::new(None, false, false),
            LibtestSuite::new(
                "acacia-render",
                CargoTestTarget::IntegrationTest("render_graph_phase_gate"),
            ),
            600,
        ),
        required_gpu_step(
            "gpu.render-timestamps",
            "native timestamp collector and optional Tracy reporting",
            vec![
                "test", "--locked", "-p", "acacia-render", "--lib",
                "--features", "profiler-tracy-gpu,parallel", "-j2",
                "gpu_profiler::native_tests::", "--",
            ],
            LibtestSelection::new(Some("gpu_profiler::native_tests::"), false, false),
            LibtestSuite::new("acacia-render", CargoTestTarget::Lib),
            600,
        ),
        required_gpu_step(
            "gpu.vfx-buffer-pool",
            "VFX GPU buffer-pool tests",
            vec![
                "test",
                "-p",
                "acacia-vfx",
                "--lib",
                "gpu::buffers::tests::",
                "--",
            ],
            LibtestSelection::new(Some("gpu::buffers::tests::"), false, false),
            LibtestSuite::new("acacia-vfx", CargoTestTarget::Lib),
            600,
        ),
        required_gpu_step(
            "gpu.cloth-mesh-output",
            "cloth GPU mesh-output tests",
            vec![
                "test",
                "-p",
                "acacia-cloth",
                "--features",
                "runtime-render",
                "--lib",
                "mesh_output::tests::gpu_",
                "--",
            ],
            LibtestSelection::new(Some("mesh_output::tests::gpu_"), false, false),
            LibtestSuite::new("acacia-cloth", CargoTestTarget::Lib),
            300,
        ),
        required_gpu_step(
            "gpu.shader-variant-cache",
            "shader GPU variant-cache tests",
            vec![
                "test",
                "-p",
                "acacia-shader",
                "--lib",
                "variant_cache::tests::",
                "--",
            ],
            LibtestSelection::new(Some("variant_cache::tests::"), false, false),
            LibtestSuite::new("acacia-shader", CargoTestTarget::Lib),
            300,
        ),
        required_gpu_step(
            "gpu.tilemap-frame-upload",
            "tilemap GPU frame-upload tests",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--lib",
                "gpu_frame::tests::",
                "--",
            ],
            LibtestSelection::new(Some("gpu_frame::tests::"), false, false),
            LibtestSuite::new("acacia-tilemap", CargoTestTarget::Lib),
            300,
        ),
        required_gpu_step(
            "gpu.downlevel-storage-buffer-contract",
            "four-storage-buffer downlevel pipeline contract",
            vec![
                "test",
                "-p",
                "acacia-gpu-test-support",
                "--test",
                "downlevel_storage_buffers",
                "four_storage_buffer_limit_accepts_every_shaped_pipeline_and_rejects_five",
                "--",
                "--exact",
                "--nocapture",
            ],
            LibtestSelection::new(
                Some("four_storage_buffer_limit_accepts_every_shaped_pipeline_and_rejects_five"),
                true,
                false,
            ),
            LibtestSuite::new(
                "acacia-gpu-test-support",
                CargoTestTarget::IntegrationTest("downlevel_storage_buffers"),
            ),
            600,
        ),
        required_gpu_step(
            "gpu.render2d-frame",
            "2D frame preparation and viewport pixel contracts",
            vec!["test", "-p", "acacia-shader-aot", "--test", "render2d_frame", "--"],
            LibtestSelection::new(None, false, false),
            LibtestSuite::new(
                "acacia-shader-aot",
                CargoTestTarget::IntegrationTest("render2d_frame")),
            600,
        ),
        required_gpu_step(
            "gpu.render3d-bindings",
            "four-group 3D geometry and lighting pixel contracts",
            vec!["test", "-p", "acacia-shader-aot", "--test", "render3d_bindings", "--"],
            LibtestSelection::new(None, false, false),
            LibtestSuite::new(
                "acacia-shader-aot",
                CargoTestTarget::IntegrationTest("render3d_bindings")),
            600,
        ),
        required_gpu_step(
            "gpu.ui-pixels",
            "UI composition, text, and atlas pixel contracts",
            vec!["test", "-p", "acacia-shader-aot", "--test", "ui_pixels", "--"],
            LibtestSelection::new(None, false, false),
            LibtestSuite::new(
                "acacia-shader-aot",
                CargoTestTarget::IntegrationTest("ui_pixels")),
            600,
        ),
        required_gpu_step(
            "gpu.ui-layer-graph",
            "UI isolated layer render graph contracts",
            vec![
                "test", "-p", "acacia-ui-paint", "--features", "shader-authoring",
                "--test", "layer_graph", "--",
            ],
            LibtestSelection::new(None, false, false),
            LibtestSuite::new(
                "acacia-ui-paint",
                CargoTestTarget::IntegrationTest("layer_graph")),
            600,
        ),
        required_gpu_step(
            "gpu.window-frame-capture",
            "window frame capture GPU readback contracts",
            vec![
                "test", "-p", "acacia-winit", "--features", "frame-capture",
                "--lib", "capture::tests::", "--",
            ],
            LibtestSelection::new(Some("capture::tests::"), false, false),
            LibtestSuite::new("acacia-winit", CargoTestTarget::Lib),
            300,
        ),
    ]
}

pub(crate) fn gpu_inventory_steps() -> Vec<Step> {
    vec![
        required_gpu_step(
            "gpu.ordered-backend-recording",
            "GPU ordered backend recording contract",
            vec![
                "test",
                "-p",
                "acacia-gpu",
                "--test",
                "ordered_backend_recording",
                "linked_backend_preserves_concurrently_recorded_packet_order",
                "--",
                "--exact",
            ],
            LibtestSelection::new(
                Some("linked_backend_preserves_concurrently_recorded_packet_order"),
                true,
                false,
            ),
            LibtestSuite::new(
                "acacia-gpu",
                CargoTestTarget::IntegrationTest("ordered_backend_recording")),
            300,
        ),
        required_gpu_step(
            "gpu.acacia-gpu-library",
            "acacia-gpu library adapter contracts",
            vec![
                "test",
                "-p",
                "acacia-gpu",
                "--features",
                "compute",
                "--lib",
                "--",
            ],
            LibtestSelection::new(None, false, false),
            LibtestSuite::new(
                "acacia-gpu",
                CargoTestTarget::Lib)
            ,
            600,
        ),
        required_gpu_step(
            "gpu.animation-morph-target",
            "animation morph-target GPU ownership contract",
            vec![
                "test",
                "-p",
                "acacia-animation3d",
                "--features",
                "runtime-render,acacia-loader/authoring",
                "--lib",
                "systems::tests::static_morph_override_replaces_and_destroys_previous_gpu_buffer",
                "--",
                "--exact",
            ],
            LibtestSelection::new(
                Some(
                    "systems::tests::static_morph_override_replaces_and_destroys_previous_gpu_buffer",
                ),
                true,
                false,
            ),
            LibtestSuite::new(
                "acacia-animation3d",
                CargoTestTarget::Lib),
            300,
        ),
        required_gpu_step(
            "gpu.material-light-upload",
            "photometric light upload contract",
            vec![
                "test",
                "-p",
                "acacia-material",
                "--lib",
                "lit_plugin::tests::prepare_lights_",
                "--",
            ],
            LibtestSelection::new(Some("lit_plugin::tests::prepare_lights_"), false, false),
            LibtestSuite::new(
                "acacia-material",
                CargoTestTarget::Lib),
            300,
        ),
        required_gpu_step(
            "gpu.material-lod-mesh",
            "material LOD mesh GPU resolution contract",
            vec![
                "test",
                "-p",
                "acacia-material",
                "--lib",
                "systems::tests::resolve_lod_gpu_mesh_swaps_to_selected_lod_with_fallbacks",
                "--",
                "--exact",
            ],
            LibtestSelection::new(
                Some("systems::tests::resolve_lod_gpu_mesh_swaps_to_selected_lod_with_fallbacks"),
                true,
                false,
            ),
            LibtestSuite::new(
                "acacia-material",
                CargoTestTarget::Lib),
            300,
        ),
        required_gpu_step(
            "gpu.material-instance-upload-dedup",
            "material instance buffer upload dedup contract",
            vec![
                "test",
                "-p",
                "acacia-material",
                "--lib",
                INSTANCE_UPLOAD_DEDUP_PROBE,
                "--",
                "--exact",
            ],
            LibtestSelection::new(Some(INSTANCE_UPLOAD_DEDUP_PROBE), true, false),
            LibtestSuite::new("acacia-material", CargoTestTarget::Lib),
            300,
        ),
        required_gpu_step(
            "gpu.material-unlit-vertex-override",
            "batched unlit vertex-override exclusion contract",
            vec![
                "test",
                "-p",
                "acacia-material",
                "--lib",
                UNLIT_VERTEX_OVERRIDE_PROBE,
                "--",
                "--exact",
            ],
            LibtestSelection::new(
                Some(UNLIT_VERTEX_OVERRIDE_PROBE),
                true,
                false,
            ),
            LibtestSuite::new(
                "acacia-material",
                CargoTestTarget::Lib),
            300,
        ),
        required_gpu_step(
            "gpu.light2d-plugin",
            "Light2D plugin GPU bootstrap contract",
            vec![
                "test",
                "-p",
                "acacia-light2d",
                "--test",
                "plugin",
                "light2d_plugin_bootstraps_gpu_resources_when_device_present",
                "--",
                "--exact",
            ],
            LibtestSelection::new(
                Some("light2d_plugin_bootstraps_gpu_resources_when_device_present"),
                true,
                false,
            ),
            LibtestSuite::new(
                "acacia-light2d",
                CargoTestTarget::IntegrationTest("plugin")),
            300,
        ),
        required_gpu_step(
            "gpu.shell-model-thumbnails",
            "editor shell model-thumbnail GPU contracts",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--bin",
                "acacia-editor-shell",
                "--no-default-features",
                "--features",
                "editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-tilemap,editor-package-acacia-timeline,editor-package-acacia-ui,editor-package-acacia-video",
                "app::background_work::model_thumbnails::tests::gpu_tests::",
                "--",
            ],
            LibtestSelection::new(
                Some("app::background_work::model_thumbnails::tests::gpu_tests::"),
                false,
                false,
            ),
            LibtestSuite::new(
                "acacia-editor-shell",
                CargoTestTarget::Bin("acacia-editor-shell"))
            .unix_only(),
            // 476s observed on the software adapter while sharing the host
            // with the rest of the tier; leave headroom for scheduling jitter.
            1_200,
        )
        .requiring_host(HostPlatform::UnixDesktop),
        required_gpu_step(
            "gpu.scripting-ffi-readback",
            "scripting FFI GPU readback contract",
            vec![
                "test",
                "-p",
                "acacia-scripting-ffi",
                "--features",
                "acacia-compute",
                "--lib",
                "ffi::compute::tests::readback_ffi_gpu_path_roundtrips_unaligned_buffer",
                "--",
                "--exact",
            ],
            LibtestSelection::new(
                Some("ffi::compute::tests::readback_ffi_gpu_path_roundtrips_unaligned_buffer"),
                true,
                false,
            ),
            LibtestSuite::new(
                "acacia-scripting-ffi",
                CargoTestTarget::Lib),
            300,
        ),
    ]
}
