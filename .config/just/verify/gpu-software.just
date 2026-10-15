# project test live renderer frame evidence
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.project-tests-capture", "timeout=1800", "host=unix-desktop", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-project-tests-capture:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-runtime --lib full::testing::tests::rendering_tests --features project-tests,import-worker-fixtures

# project test authoring mutation, undo, and scoped viewport capture
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.project-tests-editor-capture", "timeout=1800", "host=unix-desktop", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
gpu-software-project-tests-editor-capture: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-runtime --lib full::testing::editor_rendering_tests --features project-tests,import-worker-fixtures

# viewport capture freshness and failed readback rejection
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.project-tests-viewport-capture", "timeout=1800", "host=unix-desktop", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-project-tests-viewport-capture:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-host --lib viewport::tests::capture

# runtime offscreen render tests
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.runtime-offscreen-render", "timeout=600", "host=unix-desktop", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-runtime-offscreen-render:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --test render_frame --

# GPU texture readback tests
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.texture-readback", "timeout=450", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-texture-readback:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration -- texture_readback::

# GPU ordered compute-copy-readback contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.ordered-compute-readback", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-ordered-compute-readback:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-rhi-wgpu --lib headless_tests::ordered_compute_copy_readback_matches_independent_oracle_and_negative_control -- --exact --nocapture

# video surface presentation readback
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.video-presentation", "timeout=600", "host=unix-desktop", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_VIDEO_PRESENTATION_ARTIFACT_DIR", justfile_directory() / "target/acacia-dev/video-presentation-readback")]
gpu-software-video-presentation:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --test integration -- --ignored --nocapture

# GPU phase-gate integration tests
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.phase-gate", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-phase-gate:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration -- gpu_phase_gate::

# GPU particle kernels against the CPU backend, in 3D and 2D
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.particle-parity", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-particle-parity:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- vfx_particles

# GPU resource stress tests
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.stress", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-stress:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration -- gpu_stress::

# render GPU allocation tests
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.render-allocator", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-render-allocator:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-render --lib allocator::tests:: --

# render graph GPU execution tests
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.render-execute", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-render-execute:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-render --lib execute::tests:: --

# render graph GPU phase-gate tests
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.render-phase-gate", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-render-phase-gate:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-render --test integration -- render_graph_phase_gate::

# native timestamp collector and optional Tracy reporting
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.render-timestamps", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-render-timestamps:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-render --lib --features profiler-tracy-gpu,parallel -j2 gpu_profiler::native_tests:: --

# wgpu timestamp readback and cleanup
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.wgpu-timestamps", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-wgpu-timestamps:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-rhi-wgpu --lib timestamps::tests:: --

# VFX GPU buffer-pool tests
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.vfx-buffer-pool", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-vfx-buffer-pool:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-vfx --lib gpu::buffers::tests:: --

# cloth GPU mesh-output tests
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.cloth-mesh-output", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-cloth-mesh-output:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-cloth --features runtime-render --lib mesh_output::tests::gpu_ --

# shader GPU variant-cache tests
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.shader-variant-cache", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-shader-variant-cache:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader --lib variant_cache::tests:: --

# tilemap GPU frame-upload tests
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.tilemap-frame-upload", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-tilemap-frame-upload:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-tilemap --lib gpu_frame::tests:: --

# four-storage-buffer downlevel pipeline contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.downlevel-storage-buffer-contract", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-downlevel-storage-buffer-contract:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu-test-support --test integration four_storage_buffer_limit_accepts_every_shaped_pipeline_and_rejects_five -- --exact --nocapture

# 2D frame preparation and viewport pixel contracts
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.render2d-frame", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-render2d-frame:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- render2d_frame::

# four-group 3D geometry and lighting pixel contracts
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.render3d-bindings", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-render3d-bindings:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- render3d_bindings::

# UI composition, text, and atlas pixel contracts
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.ui-pixels", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-ui-pixels:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- ui_pixels::

# UI isolated layer render graph contracts
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.ui-layer-graph", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-ui-layer-graph:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-ui-paint --features shader-authoring --test integration -- layer_graph::

# window frame capture GPU readback contracts
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.window-frame-capture", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-window-frame-capture:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-winit --features frame-capture --lib capture::tests:: --

# GPU ordered backend recording contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.ordered-backend-recording", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-ordered-backend-recording:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration ordered_backend_recording::linked_backend_preserves_concurrently_recorded_packet_order -- --exact

# acacia-gpu library adapter contracts
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.acacia-gpu-library", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-acacia-gpu-library:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --features compute --lib --

# animation morph-target GPU ownership contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.animation-morph-target", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-animation-morph-target:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-animation3d --features runtime-render,acacia-loader/authoring --lib systems::tests::static_morph_override_replaces_and_destroys_previous_gpu_buffer -- --exact

# photometric light upload contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.material-light-upload", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-material-light-upload:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib lit_plugin::tests::prepare_lights_ --

# material LOD mesh GPU resolution contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.material-lod-mesh", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-material-lod-mesh:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib systems::tests::resolve_lod_gpu_mesh_swaps_to_selected_lod_with_fallbacks -- --exact

# material instance buffer upload dedup contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.material-instance-upload-dedup", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-material-instance-upload-dedup:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib instance_gpu_buffer::tests::unchanged_instances_do_not_queue_another_upload -- --exact

# batched unlit vertex-override exclusion contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.material-unlit-vertex-override", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-material-unlit-vertex-override:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib gpu_driven_unlit::live::tests::vertex_overridden_entity_stays_on_legacy_unlit_path -- --exact

# Light2D plugin GPU bootstrap contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.light2d-plugin", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-light2d-plugin:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-light2d --test integration plugin::light2d_plugin_bootstraps_gpu_resources_when_device_present -- --exact

# editor shell model-thumbnail GPU contracts
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.shell-model-thumbnails", "timeout=1200", "host=unix-desktop", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-shell-model-thumbnails:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-shell --bin acacia-editor-shell --no-default-features --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-tilemap,editor-package-acacia-timeline,editor-package-acacia-ui,editor-package-acacia-video app::background_work::model_thumbnails::tests::gpu_tests:: --

# scripting FFI GPU readback contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.scripting-ffi-readback", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-scripting-ffi-readback:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-scripting-ffi --features acacia-compute --lib ffi::compute::tests::readback_ffi_gpu_path_roundtrips_unaligned_buffer -- --exact

# shell viewport model tests
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.shell-viewport-model", "timeout=1800", "host=unix-desktop", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-shell-viewport-model:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-shell --test integration --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui --

# host viewport model tests
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.host-viewport-model", "timeout=1410", "host=unix-desktop", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
[env("RUST_TEST_THREADS", "1")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
gpu-software-host-viewport-model: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-host --features import-worker-fixtures --lib -- --skip managed_editor::

# shell viewport presentation tests
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.shell-viewport-presentation", "timeout=600", "host=unix-desktop", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-shell-viewport-presentation:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-shell --bin acacia-editor-shell --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui viewport::presentation_tests:: --
