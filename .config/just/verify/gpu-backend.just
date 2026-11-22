# GPU texture readback tests
[private]
[group("gpu"), group("gpu-readback"), group("host")]
[metadata("id=gpu.texture-readback", "timeout=450", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-texture-readback:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration --locked -- texture_readback::

# GPU transfer statistics
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.transfer-statistics", "timeout=450", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-transfer-statistics:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration --locked -- transfer_statistics::

# GPU texture uploads copy their bytes once
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.upload-copies", "timeout=450", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-upload-copies:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration --locked -- upload_copies::

# GPU ordered compute-copy-readback contract
[private]
[group("gpu"), group("gpu-readback"), group("macos")]
[metadata("id=gpu.ordered-compute-readback", "timeout=300", "host=macos-aarch64", "probe=gpu-adapter-hardware", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "hardware")]
gpu-ordered-compute-readback:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-rhi-wgpu --lib headless_tests::ordered_compute_copy_readback_matches_independent_oracle_and_negative_control --locked -- --exact --nocapture

# video surface presentation readback
[private]
[group("gpu"), group("gpu-readback"), group("dev-only-host")]
[metadata("id=gpu.video-presentation", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_VIDEO_PRESENTATION_ARTIFACT_DIR", justfile_directory() / "target/acacia-dev/video-presentation-readback")]
gpu-video-presentation:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --test integration --locked -- --ignored --nocapture

# GPU phase-gate integration tests
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.phase-gate", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-phase-gate:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration --locked -- gpu_phase_gate::

# GPU resource stress tests
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.stress", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-stress:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration --locked -- gpu_stress::

# wgpu timestamp readback and cleanup
[private]
[group("gpu"), group("macos")]
[metadata("id=gpu.wgpu-timestamps", "timeout=600", "host=macos-aarch64", "probe=gpu-adapter-hardware", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "hardware")]
gpu-wgpu-timestamps:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-rhi-wgpu --lib timestamps::tests:: --

# four-storage-buffer downlevel pipeline contract
[private]
[group("gpu"), group("macos")]
[metadata("id=gpu.downlevel-storage-buffer-contract", "timeout=600", "host=macos-aarch64", "probe=gpu-adapter-hardware", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "hardware")]
gpu-downlevel-storage-buffer-contract:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu-test-support --test integration four_storage_buffer_limit_accepts_every_shaped_pipeline_and_rejects_five --locked -- --exact --nocapture

# GPU ordered backend recording contract
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.ordered-backend-recording", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-ordered-backend-recording:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration ordered_backend_recording::linked_backend_preserves_concurrently_recorded_packet_order --locked -- --exact

# acacia-gpu library adapter contracts
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.acacia-gpu-library", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-acacia-gpu-library:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --features compute --lib --locked --

# Native Vulkan RHI tests enumerate both adapter classes themselves.
[private]
[group("gpu"), group("linux")]
[metadata("id=gpu.rhi-ash-library", "timeout=900", "host=linux-x86_64", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-rhi-ash-library:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-rhi-ash --lib --tests --locked

# Vulkan Video decode or explicit decline on the native Vulkan device.
[private]
[group("gpu"), group("linux")]
[metadata("id=gpu.video-vulkan-decode", "timeout=900", "host=linux-x86_64", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-video-vulkan-decode:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video-vulkan --lib --tests --locked -- --nocapture

# Vulkan Video AV1 decode on the hardware adapter, where the decoder accepts it
[private]
[group("gpu"), group("linux")]
[metadata("id=gpu.video-vulkan-av1-hardware", "timeout=900", "host=linux-x86_64", "probe=vulkan-av1-decoder", "resource=gpu", "kind=libtest", "optional=true")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "hardware")]
gpu-video-vulkan-av1-hardware:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video-vulkan --lib --locked -- --ignored --nocapture
