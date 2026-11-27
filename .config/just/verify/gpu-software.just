# GPU ordered compute-copy-readback contract
[private, group("gpu-software")]
[metadata("id=gpu-software.ordered-compute-readback", "timeout=300", "host=linux-x86_64", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-ordered-compute-readback:
    cargo test -p acacia-rhi-wgpu --lib headless_tests::ordered_compute_copy_readback_matches_independent_oracle_and_negative_control --locked -- --exact --nocapture

# wgpu timestamp readback and cleanup
[private, group("gpu-software")]
[metadata("id=gpu-software.wgpu-timestamps", "timeout=600", "host=linux-x86_64", "probe=gpu-adapter-software", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-wgpu-timestamps:
    cargo test --locked -p acacia-rhi-wgpu --lib timestamps::tests:: --

# four-storage-buffer downlevel pipeline contract
[private, group("gpu-software")]
[metadata("id=gpu-software.downlevel-storage-buffer-contract", "timeout=600", "host=linux-x86_64", "probe=gpu-adapter-software", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "packages=acacia-particles2d,acacia-particles3d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
[env("LP_NUM_THREADS", "0")]
gpu-software-downlevel-storage-buffer-contract:
    cargo test -p acacia-acceptance --no-default-features --features acacia-particles2d,acacia-particles3d --test integration particle_dimensions:: --locked -- --nocapture
