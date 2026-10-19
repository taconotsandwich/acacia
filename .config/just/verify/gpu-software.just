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

# mesh lightmap UV stream upload contract
[group("gpu-software"), group("linux")]
[metadata("id=gpu-software.render3d-mesh-lightmap-uv", "timeout=300", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-render3d-mesh-lightmap-uv:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-render3d --lib gpu_mesh::tests::lightmap_uv::lightmap_uvs_upload_as_their_own_vertex_stream -- --exact
