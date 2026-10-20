# GPU ordered compute-copy-readback contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.ordered-compute-readback", "timeout=300", "host=linux-x86_64", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-ordered-compute-readback:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-rhi-wgpu --lib headless_tests::ordered_compute_copy_readback_matches_independent_oracle_and_negative_control -- --exact --nocapture

# wgpu timestamp readback and cleanup
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.wgpu-timestamps", "timeout=600", "host=linux-x86_64", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-wgpu-timestamps:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-rhi-wgpu --lib timestamps::tests:: --

# four-storage-buffer downlevel pipeline contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.downlevel-storage-buffer-contract", "timeout=600", "host=linux-x86_64", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-downlevel-storage-buffer-contract:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu-test-support --test integration four_storage_buffer_limit_accepts_every_shaped_pipeline_and_rejects_five -- --exact --nocapture

# material texture instance ownership and reload contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.material-texture-lifetime", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-material-texture-lifetime:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib draw::material_bind_groups::tests::texture_lifetime::material_slots_keep_distinct_instances_of_the_same_texture_alive -- --exact


# UI view slot upload cache contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.ui-view-slots", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-ui-view-slots:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-ui-paint --lib gpu_buffers::tests:: --


# GPU transfer statistics
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.transfer-statistics", "timeout=450", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-transfer-statistics:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration -- transfer_statistics::


# per-camera renderer choice contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.material-camera-renderer", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-material-camera-renderer:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib systems::camera_renderer_tests::render3d_pipeline_builds_each_camera_with_its_renderer -- --exact


# Camera2D and Camera3D jobs sharing one frame
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.mixed-camera-jobs", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-mixed-camera-jobs:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- mixed_camera_jobs::

# UI canvases drawn in the jobs of the cameras that show them
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.mixed-camera-ui", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-mixed-camera-ui:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- mixed_camera_ui::

# per-Camera2D job pixel contracts
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.render2d-camera-jobs", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-render2d-camera-jobs:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- render2d_camera_jobs::


# GPU texture uploads copy their bytes once
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.upload-copies", "timeout=450", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-upload-copies:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration -- upload_copies::


# Passes sampling the depth a multisampled pass drew
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.msaa-depth", "timeout=600", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-msaa-depth:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- msaa_depth::


[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.runtime-present", "timeout=600", "host=unix-desktop", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-runtime-present:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --lib full::tests::present:: -- --test-threads=1

[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.host-play-cpu", "timeout=600", "host=linux-x86_64", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
gpu-software-host-play-cpu: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-host --features import-worker-fixtures --lib render_coordinator::readback::presented_tests::shared_frames::the_editors_cpu_cost_per_play_tick -- --exact --ignored --nocapture --test-threads=1

